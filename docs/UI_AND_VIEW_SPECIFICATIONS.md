# UI & View Specifications (Framework-Agnostic)

This document defines the visual layout, component hierarchy, theme tokens, view behaviors, and interactive workflows across `scry` (`scry-iced` & `scry-egui`) and standalone `scry-chan` and `scry-x`.

---

## 1. Theme & Color System (`AppPalette`, `ThemePreset`, `PluginThemeOverride`)

All UI components derive their colors dynamically from an active `AppPalette` struct containing **19 semantic color tokens**. Built-in `ThemePreset` palettes in `scry-core` include `Dark`, `Light`, `Yotsuba`, `YotsubaB`, `Tomorrow`, `Photon`, `CatppuccinMocha`, `LightsOut`, and `Custom`. Each plugin can also have an optional `PluginThemeOverride` (`theme_preset` + `custom_colors`) in `ShellSettings`: when a window's active tab belongs to a plugin with an override, `BrowserShell` re-themes that window's content area (and sidebar too unless `ShellSettings::keep_sidebar_global_theme` is enabled). No view may hardcode colors.

| Token Name | Dark Preset (`"dark"`) | Light Preset (`"light"`) | Semantic Usage |
| :--- | :--- | :--- | :--- |
| `bg_base` | `#101216` | `#f5f6fa` | Root window & main content canvas background |
| `bg_surface` | `#171922` | `#ffffff` | Sidebar, top toolbars, modal surfaces, and sensitive-media blur tint |
| `bg_card` | `#1f222e` | `#eef0f6` | Even-indexed post cards, catalog cards, standard toolbar buttons |
| `bg_card_alt` | `#1a1c27` | `#e4e7f0` | Odd-indexed post cards |
| `bg_card_hover` | `#272a39` | `#dce0eb` | Hovered buttons, cards, and interactive rows |
| `bg_input` | `#13141c` | `#e6e9f2` | Text inputs, pill badges, disabled buttons, inline/block code spans (`RichTextStyle::{InlineCode, BlockCode}`), spoilers, even nested replies / quoted cards |
| `bg_input_alt` | `#171923` | `#dce0eb` | Odd-indexed nested replies |
| `border_color` | `#2b2f40` | `#c8cede` | Standard card, button, and toolbar dividers (1px) |
| `border_subtle` | `#212534` | `#d8ddeb` | Unfocused text inputs, disabled button borders, nested reply borders |
| `accent` | `#4c72d6` | `#2f56b8` | Active tab indicator, focused card/tile border, active toggle buttons, quote/entity links |
| `accent_hover` | `#5d83e7` | `#244496` | Hovered active toggle buttons and primary actions |
| `accent_green` | `#5ea832` | `#388218` | Greentext (`>quote`), author tripcodes, unread post badges (`+N`), pinned/archived badges |
| `accent_orange` | `#df7b28` | `#c96618` | Warning badges, sticky indicators, `↩ (You)` highlights |
| `danger` | `#cf4343` | `#c23232` | 404/deleted badges, delete actions, regex/draft error indicators |
| `danger_hover` | `#e05353` | `#a82525` | Hovered destructive buttons |
| `text_primary` | `#f0f2f5` | `#1a1c24` | Body text, titles, active button labels |
| `text_secondary` | `#9aa1b5` | `#555b6e` | Subtitles, pill labels, inactive toggle button text, metadata |
| `text_muted` | `#676d82` | `#80879c` | Timestamps, placeholders, disabled text, unfocused post numbers |
| `match_highlight` | `#eaa526` | `#f0b030` | Search match borders, `MATCH` badges, duplicate tab blink border |

---

## 2. Root Application Shell & Shared Widget Primitives (`ShellCore`, `scry-iced`, `scry-egui`)

1. **Shell Window Layout:**
   - **Left Sidebar (`Sidebar`, conditional on `sidebar_visible`):** Resizable `[140px, 700px]` (default `250px`), top `[◀][▶][URL input…][→]` navigation bar (`RouteHistory` `Alt+[`/`Alt+]`), wrapping quick-action row (plugin `sidebar_header_actions()` such as `💾 Archive` from `ChanPlugin` and `✍ Compose X Post` from `XPlugin`, plus `🕓 History` and `⚙ Settings`), and virtualized/scrollable Tree Style Tab hierarchy with inline `F2` rename, right-click menu, unread/dead `TabBadge` rollups, and intra-/cross-window drag-and-drop & tear-off.
   - **Main Content Area:** Renders `Blank`, `scry://settings` `SettingsTab`, `scry://archive` `ArchiveExplorer` (unified cross-plugin `ThreadArchive` list with plugin filter pills, full-body search, and Markdown/JSON export), `scry://unclaimed`, 3-mode `Container` (`PluginMerged`, `UnifiedFeed`, `FolderOverview`), or the active plugin's `PluginView`.
   - **In-Window Overlays (`QuickSwitcher` & `MediaLightbox`):** `QuickSwitcher` (`Ctrl+Shift+k`) provides keyboard-driven fuzzy jumping across open tabs in all windows, `Bookmark`s (`Ctrl+Shift+d`), `VisitHistory`, `ThreadArchive`s, and shell commands; `MediaLightbox` (`Z`) opens a full-viewport image overlay over any `VirtualStream` with prev/next stepping, `Fit ↔ 1:1` zoom, and direct `SavedMedia` export (delegating video playback to an external media player).
   - **Dockable Panel Layer (`DockablePanel`):** Floating in-window overlay or detached native OS `AuxiliaryWindow` (`⠿` drag, `◢` resize, `📌` pin on workspace-scoped panels, `—`/`▢` collapse, `⬆` `AlwaysOnTop`, `↗`/`↙` detach/dock) persisted per `"<plugin_id>:<panel_key>"` in `shell.json`.
2. **Shared `UniversalCard`, Collapsed Stubs, Nested Reply Rails, `RichTextSpan<Link>`, & `CardMediaGrid`:**
   - `UniversalCardSpec` supports `media_items: Vec<CardMediaSpec>` (`0..N` stacked media slots for multi-attachment imageboard posts) and `media_after_body: bool` (rendering media below body text on `XCard`s vs side-by-side on imageboards), sized via `CardWidthMode` (`Tight`, `Fixed`, `Expand`), optional `selectable` mark checkboxes (`StreamSelection` via `Alt+s`), compact 1-line `CollapsedCardStubSpec` filter stubs (expandable via click, `Enter`/`o`, or `e`, with an inline `Collapse` header pill when expanded), and recursive nested child `UniversalCard` rails (`InlineReplyTree` up to depth 8 with alternating `bg_input` / `bg_input_alt` surfaces and intra-card attachment cycling `{` / `}`).
   - `RichTextSpan<Link>` (`scry-core`) renders uniformly across `scry-iced::rich_text` (`build_iced_rich_text_spans` + `LinkYieldingClickArea` yielding outer card/quote clicks to inner `@mention`/`#hashtag`/URL links) and `scry-egui::rich_text` (`RichTextCache` + `epaint` `Galley` `CharIndex` hit-testing with zero per-frame regex/tokenization allocation), sharing `palette.bg_input` for `InlineCode` / `BlockCode` / `Spoiler` / `Callout` spans and `split_spans_with_match_ranges` inline `match_highlight` search spans.
   - `CardMediaSpec::Grid(CardMediaGridSpec)` renders `1`–`4` media tiles (`1`: single aspect-fitted frame; `2`: side-by-side `50%/50%`; `3`: left `50%` tall + right `50%` stacked; `4`: `2×2` grid) with keyboard focus rings (`1`–`4`, `{`/`}`), per-tile `Thumbnail` → `Fit` → `FullResolution` (`1:1`, `z`) inline expansion, `▶ MP4` / `GIF` / `ALT` badges, and `AppPalette::bg_surface`-tinted `blur_rgba_box` sensitive-media blur with click/`e` reveal.
3. **Shared 4-Action `AuthRecoveryBanner` (`AuthRecoveryState` & `CookieImportSource`):**
   - Rendered identically in `scry-iced` and `scry-egui` whenever a plugin reports `CloudflareChallenge`, `SiteChallenge`, `AccountLocked`, `GuestPartialReplies`, or `MissingSession`, pairing an inline `CookieImportSource` selector (`Auto`, discovered browser/profile chips, and an always-visible `Custom Dir…` directory picker) with 4 keyboard-accessible recovery actions (`Open in Browser`, `Import from Browser`, `Paste from Clipboard`, `Retry`) without automated anti-bot/CAPTCHA solving.
4. **Universal Multi-Item Virtualization (`VirtualStream` & `VirtualGrid`):**
   - Every multi-item feed, thread, catalog, or gallery view across `ChanPlugin`, `XPlugin`, `RedditPlugin`, `RssPlugin`, `UnifiedFeed`, `ArchiveExplorer`, and all future plugins in both `scry-iced` and `scry-egui` must mount through shell `VirtualStream` or `VirtualGrid` primitives rather than unvirtualized `scrollable(column(...))`, `row(...).wrap()`, or `ScrollArea::vertical()` loops. Single-document editors (such as `NotesPlugin`) are explicitly exempt.
   - **`VirtualStream`:** Windowed vertical card sequences powered by `scry_core::VirtualStream<SubKey>`, rendered via `KeyedVirtualColumn` / `VirtualStreamController` in `scry-iced` and `EguiVirtualStreamState` + `MiddleClickAutoScroll` in `scry-egui`.
   - **`VirtualGrid`:** Windowed multi-column uniform-width card grids (such as catalogs and media galleries) backed by `scry_core::UniformGridLayout` as the single source of truth for column count and per-row height maxima, rendered via `scry-iced::view_virtual_grid` and `scry-egui::show_virtual_uniform_grid_rows`.

---

## 3. `ChanPlugin` Views (`4chan` & `8chan.moe`)

- **Board Index (`BoardView`) & `MultiBoard` (`/{b1}+{b2}+.../`, `/overboard/`, `/sfw/`):** Top `Toolbar` with board/multi-board title, page pill, `📋 Catalog` & `💾 Archive` buttons, filter input, pagination, and refresh. Renders OP `PostCard`s (with `CollapsibleContainer` capped at `op_comment_max_height`, toggleable via `c`/`C`) plus indented preview replies; `MultiBoard` cards include clickable per-board provenance pills.
- **Catalog Grid (`CatalogView`):** Wrapping responsive `VirtualGrid` (row-virtualized in `scry-iced` and `scry-egui` via `scry_core::UniformGridLayout`) of `180×260` teaser cards sortable by `Bump Order`, `Creation Date`, `Reply Count`, or `Image Count` (`s`).
- **Thread & Merged Container Views (`ThreadView`, `ContainerMergedView`):**
  - View modes: `All Posts`, `📷 Images` (`i`), `✓ Selected` (`Alt+Shift+v`), and `🖼 Gallery` (`v`).
  - Multi-Attachment `PostCard`s: Renders `0..N` `PostAttachment`s per post (cycled via `}`/`{`, all-expanded on the focused post via `Alt+e`, zoomed `Fit ↔ 1:1` via `z`), minimum text-width pushdown (`300px * font_scale`), selectable rich comments (`4chan` greentext/`>>quote`s + `8chan.moe` red/blue headers, spoilers, & inline code), inline recursive same-thread & cross-thread quote nesting (`c`/`C`, `J`/`K`, `d`), `(You)` ownership badges & inline `mode=usrdel` deletion (`D`), and background offscreen PNG `PostScreenshot` capture (`S` / `Ctrl+Shift+s` via `ScreenshotWorkerPool`).
- **Local Archive Explorer (`ArchiveView`):** Site filter (`All Sites`, `4chan`, `8chan.moe`, custom sites) + Board filter dropdown (`B`), `💾 Full Media` filter (`F`), search/filter input, `🔄 Rescan Archive` (`Alt+r`), and `↺ Rebuild DB`.
- **Tab-Scoped `QuickReplyPanel` (`"quick_reply"`):** Supports `PostDestination` (`Reply` / `NewThread`), multi-file attachments on LynxChan sites, `4chan` slider CAPTCHA and `8chan.moe` CAPTCHA/bypass flows, context-aware `#post_no` / `q` quoting, and remappable `Panel("quick_reply")` controls (`Alt+g` Sage, `Alt+u` Spoiler, `Alt+f` Randomize Filename, `Alt+i` Pin, `Alt+d` Detach, `Ctrl+p` Preview, `Ctrl+r` Reload CAPTCHA, `Ctrl+k` Editor/CAPTCHA focus, plus `AnyOpenPanel` `Ctrl+Enter`/`Ctrl+s` Submit, `Alt+v` Paste, `Alt+a` Attach).

---

## 4. `XPlugin` Views (`x.com`)

- **Conversation Thread (`ConversationThread`):**
  - Never horizontally indents top-level stream cards; supports instant `v` switching between **`Nested`** mode (`ChanPlugin`-style: ancestors, focal post, and direct replies unindented at root with sub-replies nested inline inside their parent reply cards) and **`Flat`** mode (strictly chronological `(created_at_unix, status_id)` stream at root), keeping the focused post anchored across toggles (`t` / `b` align the focused card to the top / bottom viewport edge via `SharedKeybind`, and `Ctrl+o` / `Ctrl+i` + Mouse Back / Forward step `StreamJumpList`).
  - Focal post is focused automatically on initial load (`focal_focused_once`); toolbar exposes `🌳 Nested` / `🕒 Flat` (`v`), `🚫 Pre-OP` (`B`, hides replies written before OP to filter injected platform ads), `🔁 Hide Reposts` (`H`), `🖼 Media Only` (`i`), `📌 Pinned` / `📌 Pin / Archive` (`p`), `⬇ More` (`m` for focal thread/feed, plus `M` & inline `⬇ +N more` pills for the selected post), `🔄 Auto` (`u`), and `↻ Refresh` (`r`).
- **Timelines, Profiles, Search, Bookmarks, & Lists:**
  - `HomeTimeline`: `[For You]` / `[Following]` sub-tabs (`[` / `]`) + bottom cursor pagination.
  - `UserProfile`: Header card (display name, `@handle`, bio, follower/following counts, avatar/banner) + `[Posts]`, `[Replies]`, `[Media]`, `[Likes]` sub-tabs (`[` / `]`).
  - `Search`: Query header + `[Top]`, `[Latest]`, `[Media]` sub-tabs (`[` / `]`).
  - `Bookmarks` & `List`: Authenticated paginated `XCard` streams (hydrating offline-first from `XStore::feed_views` on normal tabs).
- **Regional Trends & Explore (`Trends`):**
  - Sub-tabs (`[` / `]`): `[Regional Trends]` (WOEID-scoped ranked trend list with category/volume metadata; activating a trend opens `XRoute::Search`) plus `[For You]`, `[Trending]`, `[News]`, `[Sports]`, and `[Entertainment]` `Explore` category timelines.
  - Searchable **467-WOEID Location Picker** (`L` or toolbar location button): Filters Worldwide, country, and city `TrendLocation`s inline and updates the active tab's WOEID immediately.
- **`XCard` Anatomy, Inline Nested Replies, & Interactive Footer:**
  - Header (`Display Name`, `@handle`, verified/protected indicators, relative/UTC timestamp, `↻ Reposted by …`, `DELETED (Archived)` ghost badge, `📌` pinned indicator), clickable `↩ Replying to @handle` parent chip (`@handle` styled in `palette.accent`), `Replies:` backlink pills (`↪ @handle` / `❝ @handle` + `💬 Show N replies` / `⬇ +N more`) that expand/collapse recursive inline nested `UniversalCard`s up to depth 8 (`c`, `C`, `J`/`K`, `d`, `✕`), full `note_tweet` unwrapped body text (`@mention` spans colored in `palette.accent` like `ChanPlugin` `>>quote` links and clickable -> `UserProfile`, `urls[]` expanded past `t.co` and colored/underlined in `palette.accent`), 1-level embedded `QuotedPost` preview card (`Alt+q` or `J` when unnested jumps inline if in-stream or opens child tab), `CardMediaGrid` (`1`–`4` tiles below body text, expandable per-tile via `e`/`1`–`4`, per-card via `Alt+e`, or stream-wide via `E`), and single-row natural-width interactive action footer (`💬 Reply` (`q`), `↻ Repost` (`R`), `♥ Like` (`f`), `🔖 Bookmark` (`s`), `▶ Play` (`O`, `yt-dlp` download+archive+native player or direct native player link), `📌 Archive` (`p`), `↗ Web` (`w`), `y` copy text, plus `🗑 Delete` (`D`) on own posts matched via `twid`). Top route/container view headers wrap responsively across rows without overlapping titles.
- **Workspace-Scoped `XComposer` (`"x_composer"` `DockablePanel`):**
  - Separate `normal` (`plugins/x/draft.json`) and ephemeral `private` draft lanes; supports `New Post`, `Reply to @handle`, and `Quote @handle` targets, live `twitter-text` `280`-weight counter + `Long-form` toggle (`Panel("x_composer")` `Alt+m`, up to `25,000` chars), up to `4` images or `1` GIF/MP4 attachment (`Alt+a` file picker, `Alt+v` clipboard paste, drag-and-drop) with per-image alt-text inputs, `Ctrl+Enter` / `Ctrl+s` chunked upload + `CreateTweet`/`CreateNoteTweet` submission, and non-destructive draft preservation on auth/rate-limit errors.

---

## 4.5 `RedditPlugin` (`reddit.com`) & `RssPlugin` (RSS / Atom / JSON Feed) Views

- **`RedditPlugin` (`RedditRoute::{Subreddit, Thread, User, Search}`):**
  - Renders `RedditSubmission`s and `RedditCommentTree`s via `VirtualStream` and `UniversalCard` across both `scry-iced` and `scry-egui` with `Threaded` vs `Flat` chronological view toggling (`v`), inline `more` comment continuation pills, NSFW/spoiler blur, `Archive` (`Ctrl+Alt+a`) / `Archive Full` (`Alt+Shift+a`), `MediaLightbox` (`Z`), `SavedMedia` export (`Alt+Shift+m` / `Ctrl+Alt+m`), and full `StreamSelection` (`Alt+s`, `Ctrl+Alt+s`, `Alt+Shift+v`) + offscreen `StreamScreenshot` (`S`, `Ctrl+Shift+s`, `Alt+Shift+s`, respecting collapsed comment branches on `Thread` and suppressing disk writes in `PrivateTab`s).
- **`RssPlugin` (`RssRoute::{Subscriptions, Feed, Article}`):**
  - Renders `Subscriptions` overview, per-feed `FeedEntry` streams, and individual `Article` views via `VirtualStream` and `UniversalCard` across both `scry-iced` and `scry-egui` with read/unread toggles (`m`), unread-only filtering (`u`), OPML import/export, `Archive` (`Ctrl+Alt+a`) / `Archive Full` (`Alt+Shift+a`), `MediaLightbox` (`Z`), `SavedMedia` export, and full `StreamSelection` + offscreen `StreamScreenshot` (`S`, `Ctrl+Shift+s`, `Alt+Shift+s`, respecting `PrivateTab` disk suppression).

---

## 5. Container Views & Standalone/Tab Settings (`scry://settings`)

- **3-Mode `Container` Tabs (`ContainerViewMode`):** `Auto`, `PluginMerged` (chronological multi-thread/multi-site stream in `ChanPlugin`, or chronological deduplicated `XCard` stream across child X timelines/profiles/searches/lists in `XPlugin`, automatically refreshed via `PluginEvent::ContainerInputsChanged` whenever descendant tabs open, close, reorder, or load), cross-plugin `UnifiedFeed` (`FeedItem` stream with quick-filter bar, `FeedFilterRule` `Hide` / `CollapseStub` support, `StreamSelection` + offscreen `StreamScreenshot` capture preserving collapsed filter stubs, inline search-match highlights, and full `SharedKeybind` parity: `j`/`k`, `g`/`G`, `Ctrl+o`/`Ctrl+i` + Mouse Back/Forward `StreamJumpList`, `t`/`b` card edge-alignment, `ArrowUp`/`ArrowDown` `80px` & `Ctrl+u`/`Ctrl+d` page scrolling, `e`/`E` inline media expansion, `z` `1:1` zoom, `Alt+s`/`Ctrl+Alt+s`/`Alt+Shift+v`/`S`/`Ctrl+Shift+s`/`Alt+Shift+s` selection & screenshots, `O` external media playback, `r` child-tab refresh, `y` copy summary/URL, `w` open in external browser), and `FolderOverview`.
- **Settings (`SettingsWindow` via `Ctrl+,` & `scry://settings[/<section>]`):**
  - **Global `Shell` Sections:** `Appearance` (global theme, **Display & Typography** including global `post_font_size` [`9–28pt`, default `13pt`, flowing via `PluginViewContext` / `EguiViewContext` and scaled proportionally via `scry_core::post_font_scale` across `ChanPlugin`, `XPlugin`, `RedditPlugin`, `RssPlugin`, `NotesPlugin`, and `UnifiedFeed`], sidebar tabs, desktop notifications, smooth scrolling, per-plugin theme overrides, `Unified Feed Cards`, and `Unified Feed Content Filters` [hybrid Quick-Add + compact `FeedFilterRule` toggles + two-way synced `unified_feed_filter_rules_text` `TextArea`]), `Archiving & Retention` (global `RetentionPolicy`, `RollingCache` budget & plugin-agnostic `AppRollingCacheStats` per-plugin breakdown + `Clear Rolling Cache`, `SavedMedia` folder `PathRow`), `Media & Playback` (`Expanded Image Scaling`, `Media Memory & Residency` [`MediaResidencyPolicy`, `MediaPinScope`, typable `media_warm_budget_mib`], and `External Media Playback` [global `custom_media_player_command` & `yt_dlp_command`]), `Screenshots` (global `ScreenshotStorageMode` [`CentralDirectory` vs `ArchiveRelative`], `screenshots_directory` `PathRow`, `screenshot_save_to_archive`, `screenshot_copy_to_clipboard`, `screenshot_render_width`, and token-expanded `ScreenshotFilenameConfig`, migrating legacy `chan:screenshots`), `Keybindings`, `Session & Privacy` (unified multi-plugin cookie & `User-Agent` manager with `CookieImportSource` selector [`Auto`, specific browser/profile, `CustomDir`]), `Plugins` (enable/disable & URL-claiming priority order; omitted in standalone `scry-chan` and `scry-x` chrome), and `Backup & Reset`.
  - **Searchable, Scoped, Zero-Shift 3-Track `Keybindings` Surface (`SettingsControlSpec::KeybindCaptureRow` & `SectionHeader`):**
    - **Top Filter Card:** Instant `Filter by action, category, or chord…` search input, `Modified Only` toggle, scope filter pills (`All`, `Shared Stream & Composer`, `Shell`, and enabled plugins — always including `Shared Stream & Composer` even in standalone `scry-chan` and `scry-x`), and a single non-duplicated reset confirmation slot.
    - **Title-Case `SectionHeader` Dividers:** `12pt` strong heading + subtle bottom rule grouping `Shell`'s 42 actions (`Navigation & History`, `Tabs & Windows`, `Tree Structure`, `Search & Appearance`), `Shared Stream & Composer`'s 54 universal actions (`Stream Navigation`, `Inline Reply Nesting`, `Media & Stream Actions`, `Screenshots & Selection`, `Composer & Replies`, `Archiving`), and every plugin's unique sections, with compact `3px` vertical spacing between keybind rows.
    - **Locked `30px` Left-to-Right 3-Track `KeybindCaptureRow` (`26px` `KEYBIND_CONTROL_HEIGHT` in `scry-iced::settings_form` & `scry-egui::settings_view`, stacking cleanly into 2 rows only when `detail_width < 500px`):**
      - **Track 1 (`Fill`):** Action label + modified dot + compact inline `⚠` cross-scope overlap badge (`SettingsBadgeSpec` with full hover tooltip detail; zero page-shifting warning callouts).
      - **Track 2 (`220px` fixed width at an identical X-coordinate across every row):** Direct-type chord input (`Unbound` placeholder) staging edits locally in `SettingsController` without mutating settings or conflict-stripping other rows mid-keystroke, committing on `Enter`, `✓ Save`, or input blur (`""` commits `Unbound`; invalid syntax highlights with a `danger` border and reverts cleanly on blur/`Escape`), and swapping in-place to live capture (`● Press keys…`) when `Record` is clicked with `0.0px` X/Y shift.
      - **Track 3 (`124px` fixed width):** `64px` `Record` / `✓ Save` button + `6px` gap + permanent `54px` `Reset` / `Cancel` button (rendered disabled/muted when unmodified rather than omitted).
  - **Canonical Plugin Settings Section Taxonomy:** Content plugins follow a unified section order and naming convention: (1) `Reading`, (2) `Session & Auth`, (3) `Archiving & Storage`, (4) plugin-specific extras (e.g. `External Archives`), and (5) `Filters`.
  - **5 `Chan` Sections (`ChanCore::name() == "Chan"`):** `chan:general` (`Reading`, including multi-site `SiteRegistry` & `default_site`), `chan:auth` (`Session & Auth`), `chan:storage` (`Archiving & Storage`), `chan:external_archives` (`External Archives`), `chan:filters` (`Filters`, multi-field text rules supporting `stub;` / `collapse_stub;` and `highlight;`).
  - **4 `X` Sections:** `x:reading` (`Reading`, default `Nested`/`Flat` mode, `hide_posts_before_op` pre-OP platform ad filter, `CardWidthMode`, default WOEID trend location, typable auto-refresh interval stepper, `XExternalPlaybackMode` [`DownloadArchiveThenPlay` via `yt-dlp` -> `XStore` -> native player vs `OpenLinkInPlayer`] using global `External Media Playback` commands), `x:session` (`Session & Auth`, `.x.com` session status badges & browser cookie import), `x:storage` (`Archiving & Storage`, shared `build_archive_settings_card` with `Inherit Global Archiving & Rolling Cache` toggle + per-plugin `RetentionPolicy` [`RollingWithArchived`, `ArchiveEverything`, `ArchivedOnly`], typable rolling age/size steppers, `Download Full Media on Archive`, cached `XStoreStats`, manual `Prune Rolling Cache Now`, separate `ThreadArchive Directory` & `Rolling Cache Directory` `PathRow`s, and `XArchiveNamingConfig` folder/media filename templates with live preview), and `x:filters` (`Filters`, hybrid Quick-Add + compact `XFilterRule` toggles + two-way synced `x_filter_rules_text` `TextArea` & `blur_sensitive_media`).
  - **4 `Reddit` Sections:** `reddit:reading` (`Reading`, default `Threaded`/`Flat` mode, default subreddit/comment sorts, max comment indent depth, stale auto-refresh, NSFW/spoiler blur, `CardWidthMode` + max width), `reddit:session` (`Session & Auth`, `reddit.com` cookie session status, `User-Agent`, request pacing & rate-limit enforcement), `reddit:storage` (`Archiving & Storage`, shared `build_archive_settings_card` with `Inherit Global Archiving & Rolling Cache` toggle + per-plugin `RetentionPolicy`, age/size steppers, `Download Full Media on Archive`, cached `RedditStoreStats`, manual `Prune Rolling Cache`, data directory `PathRow`), and `reddit:filters` (`Filters`, submission & comment filter rules supporting `;stub` and `;hide`).
  - **2 `RSS` Sections:** `rss:general` (`General`, unread-only default, auto-refresh interval, `CardWidthMode`, OPML import/export) and `rss:archiving` (`Archiving`, shared `build_archive_settings_card` with `Inherit Global Archiving & Rolling Cache` toggle + per-plugin `RetentionPolicy`, rolling cache prune, and data directory `PathRow`).
  - **1 `Workspace Notes` Section:** `notes:general` (`Reading`).

---

## 6. Bottom In-Page Search Bar (`SearchBar`, keys `/` & `Ctrl+Shift+f`)

Floating bottom bar powered by `CompiledTextMatcher` supporting `/regex/flags` and Unicode case-insensitive substring queries (graceful literal-substring fallback on malformed regex), match counter (`"{current}/{total}"` or `"No matches"`), `▲` Prev (`N`), `▼` Next (`n`) recording pre-jump `StreamJumpList` entries (`Ctrl+o` / `Ctrl+i` restoration), inline `RichTextSpan` match highlights across `UnifiedFeed`, `ChanPlugin`, `XPlugin`, and `NotesPlugin`, `Highlight` toggle, and `✕` Close (`Escape`).

---

## 7. `iced` (`0.15-dev` `master`) Widget, Layout & Offscreen Rendering Conventions

- **Type-Erased `Element` Conversion (`.boxed()`, NOT `.into()`):** Import `use iced::Widget;` and call `.boxed()` to convert widgets into `Element<'a, Message>`.
- **`text_input` Value Ownership:** Pass owned `String` (`val.clone()`) when constructing `text_input` over borrowed loop locals.
- **Palette Resolution:** Resolve colors exclusively from `AppPalette` (`SettingsController::{global_palette, content_palette, sidebar_palette}`).
- **Stream & Grid Virtualization:** Mount vertical multi-item streams through `KeyedVirtualColumn` / `VirtualStreamController` (`VirtualStream`) and multi-column card grids through `view_virtual_grid` (`VirtualGrid` over `scry_core::UniformGridLayout`).
- **Headless CPU (`tiny-skia`) Screenshot Renderer:** Executed off the UI thread inside `ScreenshotWorkerPool` via `<iced::Renderer as iced::advanced::renderer::Headless>::new(settings, Some("tiny-skia"))` over pre-hydrated RGBA handles.

---

## 8. `eframe` / `egui` (`0.38`) Widget, Virtualization & Offscreen `wgpu` Conventions

- **`eframe::App::ui` & Unified `egui::Panel` (`0.38`):** Place `egui::Panel::left` / `top` / `bottom` before `egui::CentralPanel`, host secondary/settings/detached windows via `ctx.show_viewport_immediate`, and call `full_output.textures_delta.clear()` in headless `ctx.run_ui` tests.
- **Immediate-Mode Stream & Grid Virtualization:** Wrap `egui_virtual_list::VirtualList` (`.hide_on_resize(None)`) inside `EguiVirtualStreamState` + `MiddleClickAutoScroll` for `VirtualStream`s, and mount multi-column card grids through `show_virtual_uniform_grid_rows` (`VirtualGrid` over `scry_core::UniformGridLayout`).
- **Trilinear Mipmaps & Zero-HTTP `PrivateMediaBytesLoader`:** Never enable `http` or `all_loaders` on `egui_extras`. Map `MediaKey::Disk` to `file://` and `MediaKey::Ephemeral` to `private://`, render with `trilinear_mipmap_texture_options()`, and purge `private://` URIs via `ctx.forget_image` on `PrivateTab` close and `AllPrivateClosed`.
- **Headless `wgpu` Offscreen `PostScreenshot` (`render_egui_offscreen_with_options`):** Serialized via `HEADLESS_WGPU_LOCK` to avoid Mesa EGL multi-thread races, vertically tiled across `max_texture_dimension_2d`, and returning a clean diagnostic when `wgpu` is unavailable.
