# Changelog

All notable changes to **scry** are documented in this file.

## [2026.12.3] — 2026-12-24

### Highlights
- **Anti-Aliased `Lanczos3` Image Scaling & Multi-Size Tiled Residency:**
  - Upgraded `ImageScalingMode::TiledCpu` to `FilterType::Lanczos3` and unified anti-aliased scaling across `iced` and `egui` (`CardMedia`, `CardMediaGrid`, `MediaLightbox`, and oversized >2× static thumbnails).
  - Tracked active tiled sizes per surface (`surface_tiled_keys`) and post-surface `iced` draw phase (`viewport_tiled_this_frame`), keyed `WorkerQueue::tiled_jobs` by `(MediaKey, width, height)`, and pinned expanded images even when `full_key == thumbnail_key` — eliminating 60fps thumbnail ↔ full-res oscillation and worker livelock when an image renders at multiple sizes simultaneously or under heavy memory pressure.
- **UI, Rich Comment, Hint Mode & Screenshot Fixes:**
  - Annotated `(OP)` quotes with non-breaking space (`\u{00A0}(OP)`) and highlighted visible `QuoteHoverPreview` target cards across `iced` and `egui`.
  - Stripped synthetic `[code]`/`[/code]`, `[spoiler]`/`[/spoiler]`, `**`, and `==` wrapper delimiters from rendered Chan comments (while preserving raw markup for `y` copy and `ChanLineHighlighter`), handled URLs/cross-thread quotes adjacent to closing tags, normalized multi-line LynxChan `<br>` spoilers/redText, and delegated quote-hover preview spans to `build_comment_rich_spans`.
  - Fixed Chan offscreen post screenshots rendering `"Loading..."` for thumbnails by enabling `.without_progressive_async()` across Chan (`iced`/`egui`) and `scry-egui` offscreen captures plus `for_screenshot` sync guards.
  - Fixed `scry-iced` catalog thumbnails rendering at stale `18×18` placeholder bounds until `j`/`k` focus changes, hardened `KeyedVirtualColumn` / `view_virtual_grid` / `UnifiedFeed` layout cache invalidation without `measured_cache` ping-pong, and wrapped long `scry-egui` `UniversalCard` header labels (plus `Length::Fill` in `scry-iced` nested status headers) so nested reply `[x]` close buttons are never covered or starved.
  - Replaced private-tab emoji with `IconId::Mask`, aligned catalog/gallery borders, sticky tints, empty-state actions, and centered fixed-width toolbar buttons, and fixed `HintMode` collection for `quoted_card`/crosspost and Reddit external footer-pill links.
- **Performance & Non-Blocking UI Thread:**
  - Moved tab-switch cache hydration, disk stat checks, and `hn`/`x`/`forum` SQLite reads & writes off the UI thread via `spawn_blocking`, backed by architectural SQLite/emoji guardrails and a tracked pre-commit hook.
- **Architecture Deepening (ADR-0025):**
  - Deepened `StoreCoordinator` & `ArchiveMutationState` across all 5 SQLite plugins, derived `QuoteHoverPreview` maps from `StreamPageSpec` in `scry-core`, migrated `UnifiedFeed`, `XPlugin` (container toolbars, trends, screenshots, hover previews), and `ChanPlugin` Phase 1 (route toolbars & catalog view) onto `StreamPageSpec`/`StandardPluginView`, and centralized `SystemTray` lifecycle state in `ShellCore`.
- **Dependencies:**
  - Updated Cargo workspace dependencies (`thiserror 2.0.24`, `uuid 1.30.0`, `zstd 0.14.6`, `zune-jpeg 0.5.19`, `clipboard-win 5.5.1`, and transitive crates); `iced` verified at latest `master` (`1778a675`).

## [2026.12.2] — 2026-12-22

### Highlights
- **Floating Quote & Reply Hover Previews (`QuoteHoverPreview`):**
  - Added transient, non-interactive floating `QuoteHoverPreview` cards with full parity across both `iced` and `egui` frontends and all five quote-capable plugins: **Chan** (`>>local`, `>>>/board/post`, `ArchiveSubpost`, and `Replies:` backlink pills), **X** (`Replies: @handle` backlink pills), **Reddit** (`↳ >>u/author` & `↳ >>OP`), **Hacker News** (`^ author` & `^^ root`), and **Forum** (`> author (#pid)`), including inside already-expanded `InlineReplyTree` nodes and quoted cards.
  - Instant `0 ms` display for in-memory targets with locally cached thumbnails (strictly non-blocking, zero GUI-thread disk/SQLite I/O) and `150 ms` debounced off-thread archive/network resolution for unloaded Chan cross-thread targets (honoring `EndpointRateLimiter` and `PrivateTab` isolation).
  - Auto-flipping viewport-clamped placement (`560 px × 420 px`), immediate dismissal on pointer leave, wheel scroll, click/drag, tab switch, `HintMode`, window unfocus, or any open modal, excluded from `StreamScreenshot`s, and toggleable globally via `ShellSettings.quote_hover_preview` (Settings → Navigation & Scrolling).
- **Universal `iced` Drag-to-Select Text:**
  - Enabled drag-to-select across `UniversalCard`, `StandardIcedView` (Reddit, HN, Forum, RSS), `UnifiedFeed`, `XPlugin`, and `NotesIcedView` via built-in card click/middle-click handling and `link_yielding_click_area`, preserving link clicks, double/triple-click selection, and Vim keybinds.
- **Unified Multi-Attachment Gallery Sub-Focus, >4-Image Paging & Screenshots:**
  - Added per-attachment gallery sub-focus rings (`{`/`}` / `Shift+ArrowLeft`/`Shift+ArrowRight` cycling), per-tile inline expand & `1:1` zoom (`e`/`z`/`Z`), and sliding 4-tile paging windows for posts with >4 attachments across **Reddit**, **UnifiedFeed**, **X**, **Chan**, **Forum**, and **RSS** in both `iced` and `egui`, with unified multi-attachment screenshots and keybind parity.
- **Dependencies:**
  - Updated Cargo workspace dependencies (`quick-xml 0.43.0`, `tokio 1.55.0`, and transitive crates); `iced` verified at latest `master` (`1778a675`).

## [2026.12.1] — 2026-12-19

### Highlights
- **Cross-Platform System Tray (`SystemTray`) & Minimize/Close to Tray:**
  - Added optional system tray integration (`tray_icon_enabled`, `close_to_tray`, `minimize_to_tray` in Settings → General, `--start-minimized` CLI flag, `Quit Application` `Ctrl+Shift+q`, and `QuickSwitcher` Hide/Quit commands).
  - Zero-GTK Linux backend via pure-Rust D-Bus StatusNotifierItem (`ksni 0.3.9`) plus native Windows & macOS tray support (`tray-icon 0.28.0`), with dedicated full-bleed bold Tetraskele tray icons (`32×32` and `64×64` dark/light variants) and strict private-tab tooltip sanitization.
  - Native Linux Wayland/Sway close-to-tray & hide-to-tray support in `iced` (`exit_on_close_request: false` with OS-window close/reopen inside `iced::daemon`), plus Wayland `CancelClose` / `--start-minimized` guards in `egui` so compositor kill bindings (`Super+Shift+q`) are never swallowed.
- **Desktop Notifications, `WatchedTab` Subscriptions & App Icons:**
  - Added `WatchedTab` subscriptions (`Alt+Shift+w` / tab context menu / container inheritance) with combined per-thread alerts (`HighlightsAndWatched` mode), OS window-focus suppression, Windows WinRT toast notifications, post-thumbnail notification icons with app-icon fallback, and a Settings **Test Notification** button.
  - Replaced app icons with the new Tetraskele icon pack (`dark` / `light` PNGs `16`–`1024`, `.ico`, `.icns`, `.svg`, and symbolic SVG) and added Linux **AppImage** (`x86_64` & `aarch64`) release targets.
- **First-Class `ProxyPolicy` Support:**
  - Added system/direct/custom HTTP, HTTPS, and SOCKS5(h) proxy configuration across core, SDK, all plugins, `yt-dlp` / external media player, `--proxy` CLI override, and Settings → Privacy & Network (with live reload and credential redaction).
- **XDG User-Directory Defaults for Screenshots & Saved Media:**
  - Defaulted `StreamScreenshot` output to `<Pictures>/<profile>` and `SavedMedia` output to `<Downloads>/<profile>` (honoring `XDG_PICTURES_DIR`, `XDG_DOWNLOAD_DIR`, and `~/.config/user-dirs.dirs`, with portable-mode fallback notes in Settings).
- **UI, Composer, Media & Reddit Fixes:**
  - Underlined and color-differentiated quote links vs. hyperlinks across `iced` and `egui`, harmonized nested reply / quoted card surfaces & Quick Reply sub-boxes (including Yotsuba `bg_base` and softened dark-theme quote links), and fixed Quick Reply clipboard file attachments, focus-on-quote, `iced` wrapped-line arrow navigation, orphaned `TextInput` drag autoscroll freeze, and `egui` 2-frame scrollbar oscillation.
  - Stretched expanded media to fit the viewport cleanly across plugins, fixed `egui` catalog tile border clipping, fixed Reddit GIF/video playback on `'o'` (`preview.reddit_video_preview`, RedGIFs, Imgur `.gifv`, crosspost videos, HTML-scraped listings, comment inline GIFs, and `iced` 40ms GIF animation ticking), and fixed `'e'` expanded-media scroll alignment across `iced` and `egui`.
  - Isolated Chan media/thumbnail `429`/`503` rate-limiter backoff from API `catalog.json`/`thread.json` requests, superseded stale background catalog thumbnail loops on re-refresh, offloaded thumbnail disk writes to `spawn_blocking`, and cleared `manual_refresh_wave` on mid-refresh route changes.

## [2026.12.0] — 2026-12-16

Adopts `YYYY.M.PATCH` calendar versioning (CalVer) starting with this release.

### Highlights
- **Multi-Tab Selection (`TabSelection`) & Promote All Children:**
  - File-explorer-style multi-tab selection in the sidebar across both `iced` and `egui` frontends: `Ctrl/Cmd+Click` (seeds `{active, clicked}` from empty), `Shift+Click` (inclusive visible range skipping collapsed descendants), plain press-to-drag preserving multi-selection, and right-click batch context menu.
  - Keyboard selection & navigation: `Ctrl+Alt+Shift+Space` (`toggle_tab_selection`), `Ctrl+Alt+Shift+j` / `Ctrl+Shift+PageDown` (`select_next_tab_extend`), `Ctrl+Alt+Shift+k` / `Ctrl+Shift+PageUp` (`select_prev_tab_extend`), `Ctrl+Alt+j` / `Ctrl+Alt+k` added to `select_next_tab` / `select_prev_tab` (preserving `TabSelection`), unbound `select_all_tabs` / `clear_tab_selection`, and `Escape` clearing `TabSelection` before `StreamSelection`.
  - Batch operations deduplicated to maximal selected roots: same-window & cross-window drag/drop with `"N tabs"` drag badge, Move Up/Down, Indent (moves both contiguous and non-contiguous selected tabs under the preceding sibling of the top selected tab), Outdent, Collapse/Expand, Close (with undo), and Move to New Window (preserving per-tab privacy / `PrivateWindow` contagion), plus clickable `"N selected"` header clear pill.
  - **Promote All Children (`promote_child_tabs`, `Ctrl+Alt+[`, and tab context menu):** Outdents all direct children of a tab or `Container` folder one level in original order while keeping grandchildren intact.
- **New Content Plugins (WIP):**
  - **Hacker News (`hn`, WIP):** Hybrid Firebase/Algolia browsing, `Flat` (default) / `Threaded` comment trees with true recursive `UniversalCard` nesting, `Tight` card width, `CatalogGrid` with `VimGrid` 2D navigation, and SQLite (`hn_store.sqlite`) archiving.
  - **Forums (`forum`, XenForo 2.x, WIP):** Multi-engine desktop forum reader supporting XenForo 2.x sites (e.g., `vi-control.net`, `xdaforums.com`, `ignboards.com`, `xenforo.com`), quote-backlink recursive nesting, `CatalogGrid`, imported browser `User-Agent` & Cloudflare cookie preservation, and SQLite (`forum_store.sqlite`) archiving.
- **macOS, Windows & Linux Cookie Importers:**
  - Canonical `Ctrl+` bindings accept both `Cmd` (`⌘`) and physical `Ctrl` (`⌃`) on macOS (keeping `Ctrl+Tab` / `Ctrl+Shift+Tab` on physical `Ctrl`), with `Cmd+`/`Opt+` display in Settings and Keybind Cheat Sheets.
  - Added Microsoft Edge (`BrowserKind::Edge`) support across Linux, macOS, and Windows; native macOS Keychain lookup (`security-framework`) and Safari `.binarycookies` import; Windows DPAPI + AES-256-GCM Chromium `v10`/`v11` decryption (with actionable `v20` App-Bound Encryption diagnostics); Linux `kwallet-query` fallback alongside `secret-tool`; and macOS/Windows Firefox/LibreWolf/Zen `profiles.ini` root fixes.
- **UI Polish, Math Rendering, Networking & Architecture:**
  - Rendered `[math]` and `[eqn]` TeX tags as clean Unicode math on math-enabled imageboard boards (such as `/sci/`) across `iced`, `egui`, and offscreen screenshots.
  - Floating zero-shift `TabToast` overlays for copy-URL, copy-media, saved-media, archive, bookmark, and screenshot notifications with proper text wrapping, plus floating zero-shift status pill in `MediaLightbox` so Fit-zoomed images never jump.
  - Unified card-parity reply & metadata pill colors across `chan`, `x`, and `StandardPluginView`; equalized nested/preview reply font sizes with normal posts; added `TabBlinkState` flash in `egui` when re-opening an already-open background tab.
  - Enabled HTTP/2, `system-proxy`, `charset`, and `gzip`/`brotli`/`deflate`/`zstd` across workspace `reqwest` clients to prevent Cloudflare HTTP/1.1 403 challenges.
  - Extracted `scry-plugin-sdk` (15-crate workspace) to decouple site plugins from shell orchestration rebuilds, and adopted standard parsing/crypto crates (`cookie`, `cbc`, `aes-gcm`, `scraper`, `quick-xml`, `reqwest/multipart`, `mime_guess2`).
  - Fixed tab-switch & `RouteHistory` Back/Forward scroll position restoration (`y=0.0` restoration, `iced` `Tree::diff` state isolation, and per-tab `autoscroll_scrollable_keyed`), extended virtualization to `iced` & `egui` Chan Board Index / Multi-Board plus `iced` Sidebar, Quick Switcher, and Open Tabs Search, hardened `PrivateTab` cookie/storage isolation and `XClient` sandbox/capped reads, wired `ForumPlugin` `MediaLightbox` original media fetching, and added `HnPlugin` in-page `/` search & `SharedStreamAction` parity.
  - Fixed composite multi-board (`/{b1}+{b2}/` & `/catalog`) partial-cache first-visit loads so uncached or stale (`min_mtime`) constituent boards automatically refresh on open, softened multi-board origin-board pills to match thread reply pills, and wrapped elided sidebar tab-title tooltips within a `320px` max width anchored to the right of the tab row with viewport fallback (`iced` & `egui`).
  - Expanded release matrix with `macos-x86_64` (`iced`, `egui`), `windows-aarch64` (`iced`, `egui`), and `linux-x86_64` (`egui-glow`) binaries.

### Known Limitations (`v2026.12.0`)
- **Hacker News (`hn`)** and **XenForo Forums (`forum`)** plugins are **WIP**; expect ongoing layout, pagination, and site-compatibility refinements.
- macOS (`aarch64` / `x86_64`) and Windows (`x86_64` / `aarch64`) release binaries are unsigned/un-notarized.
- Headless offscreen screenshots on `egui` require the default `wgpu` backend (`egui-glow` builds return a capability diagnostic).
- On Linux Wayland with `egui` (`eframe 0.38.1`), closing a detached auxiliary window while the main window is occluded waits to destroy the OS window until the main window is refocused (upstream [emilk/egui#9296](https://github.com/emilk/egui/issues/9296) / [#9297](https://github.com/emilk/egui/pull/9297)).
- On Linux Wayland (both `iced` and `egui`), OS file drag-and-drop from file managers (e.g., Dolphin) is not yet implemented in upstream `winit 0.30` ([rust-windowing/winit#1881](https://github.com/rust-windowing/winit/issues/1881)); use `Ctrl+C` in your file manager → `Ctrl+V` (or Paste Image) in Quick Reply, the Browse button, or `WINIT_UNIX_BACKEND=x11` as a workaround.

## [0.1.0] — 2026-12-14

Initial public release of **scry**, an offline-first, keyboard-driven Tree Style Tab desktop browser and archiver written in Rust with dual native UI frontends (`iced` and `egui`) and headless CLI/MCP tooling.

### Highlights
- **Multi-Window Tree Style Tab Shell:** Collapsible hierarchical tabs, cross-window drag-and-drop and tear-off, `PrivateTab` / `PrivateWindow` strict zero-disk-write isolation, per-tab `RouteHistory`, `QuickSwitcher` (`Ctrl+Shift+k` with viewport scrolling & `PageUp`/`PageDown`), full-text `SearchOpenTabs` (`Ctrl+Shift+f`), `Bookmark`s, `VisitHistory`, desktop notifications, `Container` tabs (`PluginMerged`, `UnifiedFeed`, `FolderOverview`), per-tab `RefreshWave` coordination, and fixed-width toolbars.
- **Built-In Content Plugins:**
  - **Chan (`chan`):** `4chan` and `8chan.moe` (LynxChan) browsing, shared virtualized `CatalogGrid` catalog/gallery views, `MultiBoard` aggregation, `VimGrid` 2D catalog navigation (`h`/`j`/`k`/`l` with `Alt+Shift+g` toggle), deterministic colored `PosterId` badges with per-thread post counts, mod/admin capcodes, optional inline country & Extra Flag region names (`show_flag_names`), `{N} IPs` / `{N} IDs` thread metrics, floating active-ID highlight/step/filter-only controls (`I`, `Alt+Shift+i`, `<`, `>`), multi-attachment cards, Quick Reply / T-Captcha, `(You)` tracking, FoolFuuka 404 catchup, 4chan X filters, and SQLite (`archive.db`) archiving.
  - **X (`x`):** Personal-session `x.com` timelines, shared virtualized `CatalogGrid` catalog view with inline focusable `Load More` tile, `Flat` (default) / `Nested` conversation threads, profiles, search, bookmarks, lists, 467-WOEID regional trends, inline image & animated GIF expansion, `XComposer` with chunked media uploads, local filter rules, and two-tier SQLite (`x_store.db`) archiving.
  - **Reddit (`reddit`):** Read-only `reddit.com` / `redd.it` subreddit listings, shared virtualized `CatalogGrid` catalog view with inline focusable `Load More` tile, `Flat` (default) / `Threaded` comment trees with `more` expansion, media galleries, and SQLite (`reddit_store.sqlite`) archiving.
  - **RSS (`rss`):** Local-first RSS 2.0, Atom 1.0, and JSON Feed 1.1 reader with HTML autodiscovery, OPML 1.0/2.0 import/export, read/unread tracking, and SQLite (`rss_store.sqlite`) archiving.
  - **Notes (`notes`):** Local-first JSON workspace notes and `"quick_note"` scratchpad panel (available in source/default builds).
- **Unified Archiving, Media & Screenshots:** Two-tier `RollingCache` / `ThreadArchive` / `FullMediaArchive` retention policies, virtualized cross-plugin `ArchiveExplorer` (`scry://archive`) with OP thumbnails, site & board/container facet filters, 1-click sort buttons, body search, and Markdown/JSON export, `SavedMedia` export, byte-budgeted `MediaStore`, `MediaLightbox` (`Z`), and chrome-free offscreen PNG `StreamScreenshot`s.
- **Mouseless Navigation, `HintMode`, Theming & Filters:** 48 `ShellCommand`s (including `foot`-style `HintMode` on `Ctrl+Shift+u` / `;` with configurable `hint_label_alphabet` and `Shift`/`Ctrl`/`Alt` modifiers, full-text `SearchOpenTabs` on `Ctrl+Shift+f`, and the live searchable `F1` / `?` `KeybindCheatSheet` overlay with in-app `Export PNG` and `scry keybinds --png`), 59 `SharedKeybind`s, configurable `FocusScrollAlignment` (`Nearest Edge`, `Top When Scrolling`, `Always Top`), main Appearance defaults for card width and tight/fixed `CatalogGrid` layout with per-plugin overrides, 10 built-in `ThemePreset`s (including `Tokyo Night` and `Arc Dark`) with WCAG contrast-aware semantic pills, Vim-style `CountPrefix` (`[N]j`/`k`, `[N]g`/`G`, `[N]e`/`z`/`Z`), `StreamJumpList`, recursive `InlineReplyTree`, and `CompiledTextMatcher` regex/substring search.
- **AgentBridge & Local IPC:** Headless `--json` CLI (`fetch`, `search`, `archive`, `export`, `save-media`, `tabs`, `open`), stdio MCP JSON-RPC 2.0 server (`scry mcp`), and local-only `0600` Unix socket / Windows Named Pipe IPC.
- **Documentation & Clean-Room Spec:** Complete 14-document language-agnostic specification suite (`docs/spec/`) and adapter-scoped Rust implementation guide (`docs/impl/`).

### Known Limitations (`v0.1.0`)
- macOS (`aarch64`) and Windows (`x86_64`) release binaries are unsigned/un-notarized.
- RSS feed fetches store `ETag`/`Last-Modified` validators in SQLite but currently send unconditional `GET` requests.
- Headless offscreen screenshots on `egui` require the default `wgpu` backend (`egui-glow` builds return a capability diagnostic).
- On Linux Wayland with the `egui` (`eframe 0.38.0`) frontend, closing a detached auxiliary window (such as Quick Reply) while the main `scry` window is occluded in the background clears the window and waits to destroy the OS window until the main window is refocused (upstream [emilk/egui#9296](https://github.com/emilk/egui/issues/9296) / [#9297](https://github.com/emilk/egui/pull/9297); unaffected on X11/Windows/macOS and on the `iced` frontend).
