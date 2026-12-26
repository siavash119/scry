# scry

A fast, offline-first, mouseless Tree Style Tab desktop browser shell (**`scry`**) and dedicated standalone single-plugin applications (**`scry-chan`** and **`scry-x`**) written in Rust, supporting both **`iced`** and **`egui`** UI frontends as well as headless CLI builds:

- **`scry` (root package)**: Primary multi-plugin desktop browser (`ShellProfile::multi_plugin("scry", "scry")`) bundling **`ChanPlugin`** (`4chan` + `8chan.moe` + FoolFuuka external archives), **`XPlugin`** (`x.com` / `twitter.com` personal-session browsing, regional trends, publishing, and archiving), **`RedditPlugin`** (`reddit.com` / `redd.it` subreddit listings, comment trees, user profiles, and archiving), **`RssPlugin`** (RSS 2.0 / Atom / JSON Feed 1.1 reader, HTML autodiscovery, OPML import/export, and offline archiving), **`HnPlugin` (WIP)** (`news.ycombinator.com` hybrid Firebase/Algolia feeds, comment trees, search, and offline archiving), **`ForumPlugin` (WIP)** (multi-engine XenForo 2.x desktop forum reader pre-seeded with VI-Control, XDA Forums, and IGN Boards, plus arbitrary `forum:<url>` sites), plus optional **`NotesPlugin`** (`--features notes`, `note:` workspace notes & scratchpad).
- **`scry-chan` (`crates/scry-chan`)**: Standalone single-plugin imageboard client & archiver locked to **`ChanPlugin`** (`"scry-chan"`, isolated `~/.config/scry-chan` & `~/.local/share/scry-chan`, `scry-chan-<toolkit>.sock` IPC, and top-level imageboard CLI subcommands).
- **`scry-x` (`crates/scry-x`)**: Standalone single-plugin X client & archiver locked to **`XPlugin`** (`"scry-x"`, isolated `~/.config/scry-x` & `~/.local/share/scry-x`, `scry-x-<toolkit>.sock` IPC, and top-level X CLI subcommands).

## Getting Started

1. **Open a board, thread, or feed:** Press `Ctrl+l` to focus the address bar and paste any full URL or use a short protocol:
   - Imageboards: `4:/g/catalog`, `4:/g/110561735`, `8:/v/`, or `g+sci` (merged multi-board)
   - X: `x:home`, `x:explore`, `x:rustlang`, or any `https://x.com/.../status/...` URL
   - Reddit: `r:/r/rust`, `r:/r/rust/top`, or any thread permalink
   - RSS: `rss:https://blog.rust-lang.org/feed.xml` or `rss://subscriptions`
   - Hacker News: `hn:top`, `hn:new`, `hn:ask`, `hn:show`, `hn:42000000`, `hn:user/pg`, or `hn:search/rust`
   - Forums (XenForo 2.x): `forum:vi-control`, `forum:xdaforums`, `forum:ignboards`, `https://vi-control.net/community/`, or `forum:https://any-xenforo-site.com/...`
   - Organize tabs into a hierarchical tree with `Alt+o` / middle-click (open in background child tab), `Alt+t` (create a `UnifiedFeed` / `PluginMerged` container folder), or click a parent tab's chevron arrow to collapse/expand its branch.
2. **Sign in (optional):** Public browsing works out of the box. For logged-in X (`Home`, `Bookmarks`, posting), 4chan Pass, or Reddit session cookies, click **Import Cookies** in the auth banner or **Settings → *Plugin* → Session & Auth**, or run `scry <chan|x|reddit> import-cookies --from-browser`. Private tabs (`Ctrl+Alt+t`) never write to disk and keep account cookies isolated.
3. **Browse, jump, & view media:**
   - Navigate with `j` / `k` (next/prev), `g` / `G` (top/bottom), `c` / `J` / `K` (inline nested replies), `v` (switch `Flat` ↔ `Nested`/`Threaded`/`Gallery`/`Catalog`), `/` (in-page regex search), and `Ctrl+Alt+f` (search across all open tabs).
   - Press `;` or `Ctrl+Shift+u` to enter **`HintMode`** — overlays keyboard jump labels on visible links, quotes, backlinks, and catalog tiles (plain = primary open/nest, `Shift` = external browser / jump-to-post / catalog background, `Ctrl` = background child tab, `Alt` = copy URL).
   - Expand images and GIFs inline with `e` (or click), toggle `1:1` zoom with `z`, open the lightbox with `Z`, and press `F1` or `?` anytime for the live searchable keybind cheat sheet.
   - *Optional external tools on `PATH`:* `mpv` (or any custom player in Settings) for video/audio playback, `yt-dlp` for HLS/authenticated video streams, and `ffmpeg` for inline X animated GIF playback.
4. **Post & reply:**
   - **Chan:** Press `q` (reply to focused post) or `a` (new reply/thread) to open Quick Reply with built-in CAPTCHA, `[spoiler]`/`[code]` tags, file/clipboard image upload, and `Ctrl+Enter` to submit.
   - **X:** Press `a` (new post), `q` (reply), or `Q` (quote) to open the X composer with media upload and `Ctrl+Enter` to post.
5. **Archive offline:** Press `A` to archive/unarchive the current thread or feed in local SQLite, `Alt+Shift+a` to download full original media, `S` to quick-save focused media, and `Ctrl+Shift+a` (`scry://archive`) to browse and search your offline archive.

## Features

- **Tree Style Tab Multi-Window Shell**: Hierarchical collapsible tabs, multi-tab selection (`TabSelection` via `Ctrl/Cmd+Click`, `Shift+Click`, `Ctrl+Alt+Shift+Space`, `Ctrl+Alt+Shift+j/k`) with batch drag-and-drop, arrange, close, and tear-off, **Promote All Children** (`Ctrl+Alt+[`), cross-window drag-and-drop & tear-off, `PrivateTab`s & `PrivateWindow`s, per-tab `RouteHistory` (`Alt+[` / `Alt+]`), per-window `TabJumpList` (`Ctrl+Shift+o` / `Ctrl+Shift+i` + `Ctrl+6` last-tab ping-pong), `QuickSwitcher` (`Ctrl+Shift+k`, fuzzy jump across open tabs, `Bookmark`s, `VisitHistory`, `ThreadArchive`s, and commands with viewport scrolling & `PageUp`/`PageDown`), full-text `SearchOpenTabs` (`Ctrl+Alt+f`), cross-platform **`SystemTray`** (minimize/close to tray, `--start-minimized`, `Ctrl+Shift+q` Quit), desktop notifications with **`WatchedTab`** subscriptions (`Alt+Shift+w`) & `NextUnreadTab` (`Ctrl+Alt+u`), first-class HTTP/HTTPS/SOCKS5(h) **`ProxyPolicy`** (`--proxy` CLI override & Settings → Privacy & Network), inline `scry://settings` tabs & standalone `SettingsWindow`, and cross-plugin `Container` folders (`PluginMerged`, `UnifiedFeed`, `FolderOverview`).
- **Multi-Site Imageboards (`ChanPlugin`)**: `4chan` and `8chan.moe` (LynxChan) browsing, virtualized `CatalogGrid` catalog/gallery views, `MultiBoard` (`/{b1}+{b2}/`, `/overboard/`, `/sfw/`) aggregation, deterministic colored `PosterId` badges with per-thread post counts, mod/admin capcodes, optional inline country & Extra Flag region names (`show_flag_names`), `{N} IPs` / `{N} IDs` thread metrics, and floating active-ID highlight/step/filter-only controls (`I`, `Alt+Shift+i`, `<`, `>`), Quick Reply / New Thread posting, multi-attachment `PostCard`s (`0..N` files per post), FoolFuuka `404` recovery & cross-thread `>>>/board/post` quote resolution, offscreen PNG `StreamScreenshot`s, two-tier `RollingCache` + manual `ThreadArchive` / `FullMediaArchive` SQLite + media archiver, and 4chan X post filters.
- **Personal-Session X (`XPlugin`)**: `x.com` / `twitter.com` `ConversationThread`s (`Flat` chronological default & `Nested` modes), `Home` (`For You` / `Following`), `UserProfile`s, `Search`, `Bookmarks`, `Lists`, virtualized `CatalogGrid` catalog view with inline focusable `Load More` tile, 467-WOEID regional `Trends` & `Explore`, inline image & animated GIF expansion (via optional `ffmpeg` MP4-to-GIF transcoding), workspace-scoped post/reply/quote composer with chunked image/GIF/video uploads, local `XFilterRule`s (`Hide` or `CollapseStub`), offscreen `StreamScreenshot`s, and two-tier SQLite WAL storage (`RollingCache` + `ThreadArchive` / `FullMediaArchive`).
- **Reddit (`RedditPlugin`)**: Read-only `reddit.com` / `redd.it` browsing (`r/` subreddits, multireddits, virtualized `CatalogGrid` catalog view with inline focusable `Load More` tile, `RedditCommentTree`s in `Flat` chronological default or `Threaded` mode with `more` continuations, user profiles, and search) via public `.json` endpoints with optional session cookies, inline media expansion/zoom, client-side filters, `StreamSelection` + offscreen `StreamScreenshot`s, CLI subcommands (`download`, `import-cookies`, `screenshot`), and two-tier `RollingCache` + `ThreadArchive` / `FullMediaArchive` persistence.
- **RSS / Atom / JSON Feed (`RssPlugin`)**: Local-first RSS 2.0, Atom, and JSON Feed 1.1 reader (`rss:`/`feed:` routes + unclaimed feed URL auto-claim + HTML `FeedAutodiscovery`), OPML import/export, read/unread tracking, inline media expansion/zoom, `StreamSelection` + offscreen `StreamScreenshot`s, `UnifiedFeed` projection, and two-tier `RollingCache` + `ThreadArchive` / `FullMediaArchive` persistence.
- **Hacker News (`HnPlugin`, WIP)**: Read-only `news.ycombinator.com` & `hn.algolia.com` browsing (`Top`/`New`/`Best`/`Ask`/`Show`/`Jobs` feeds paged 30 at a time via Firebase `v0`, 1-request Algolia `items/{id}` comment trees with automatic Firebase fallback, Algolia search, and user profiles), `Stream` + virtualized `CatalogGrid` with inline focusable `Load More` tile, `Flat` chronological default & `Threaded` comment views (`c`/`C` collapse, `^ parent`/`^^ root` jumps), `HintMode`, `StreamSelection` + offscreen `StreamScreenshot`s, `UnifiedFeed` projection, `AgentBridge`, and two-tier `hn_store.sqlite` `RollingCache` + `ThreadArchive` persistence.
- **Forums (`ForumPlugin`, WIP)**: Multi-engine desktop forum reader starting with `XenForo2Engine` (pre-seeded with VI-Control, XDA Forums, and IGN Boards plus user-configurable `ForumSite`s and `forum:<url>` XenForo 2.x auto-detection), `SiteIndex`, `Subforum` / `WhatsNew` (`Stream` + virtualized `CatalogGrid`), continuous multi-page `ForumThread` streaming with quote-backlink recursive `UniversalCard` nesting (`c`/`C`/`l`/`h`/`H`/`L`/`J`/`K`), click-to-reveal spoilers, inline media & third-party embed pills, optional browser cookie import with `AuthRecoveryBanner` on Cloudflare/Bunny/Fastly `401`/`403`, `HintMode`, `StreamSelection` + offscreen `StreamScreenshot`s, `UnifiedFeed`, `AgentBridge`, and two-tier `forum_store.sqlite` archiving (including explicit rate-limited **Archive All Pages**).
- **Unified Archiving, `ArchiveExplorer`, `MediaLightbox`, & `SavedMedia`**: Global `RetentionPolicy` (`Rolling Cache + Archived`, `Archive Everything`, or `Archived Only`) with per-plugin overrides, plugin-agnostic `<cache_dir>/rolling_cache/<plugin>/` disk accounting (`AppRollingCacheStats`), virtualized cross-plugin `ArchiveExplorer` (`scry://archive` / `Ctrl+Shift+a`) with OP thumbnails, site & board/container facet filters, 1-click sort buttons (`Newest`, `Oldest`, `Most Replies`, `Title A–Z`), full-body search, and Markdown/JSON export, 1-click `Archive` (`A`) and `Archive Full` (`Alt+Shift+a`), in-window `MediaLightbox` (`Z`), direct `SavedMedia` export (`S` / `Alt+Shift+s`, open folder via `Ctrl+e`), and strict zero-disk-write `PrivateTab` isolation.
- **`AgentBridge` & Cross-Platform Local IPC**: Headless `--json` CLI subcommands (`fetch`, `search`, `archive`, `export`, `save-media`, `tabs`, `open`), built-in stdio MCP server (`scry mcp`), and local-only single-instance + RPC IPC over `0600` Unix sockets (`<app>-<toolkit>.sock`) and Windows Named Pipes (`\\.\pipe\scry-...`) with `PrivateTab`s strictly invisible and cross-platform `arboard` CLI PNG clipboard support.
- **Mouseless Vim-Style Navigation, `HintMode`, & `QuoteHoverPreview`**: Customizable multi-key chord sequences (`KeybindSequence`), 61 universal `SharedKeybind`s across plugins & `UnifiedFeed`, `foot`-style `HintMode` (`Ctrl+Shift+u` / `;`, configurable `hint_label_alphabet`) tagging visible links, quotes, backlinks, and catalog tiles with `Shift`/`Ctrl`/`Alt` modifiers, transient non-interactive `QuoteHoverPreview` popups on quote/parent links and reply backlink pills across `chan`, `x`, `reddit`, `hn`, and `forum`, configurable `FocusScrollAlignment` (`Nearest Edge`, `Top When Scrolling`, `Always Top`), Vim-style `CountPrefix` (`[N]j`/`k`, `[N]g`/`G`, `[N]e`/`z`/`Z`/`O`), user-defined short protocols (`4:`, `8:`, `x:`, `r:`, `rss:`), per-tab `StreamJumpList` (`Ctrl+o` / `Ctrl+i`), inline recursive reply nesting (`c` / `C`, `J` / `K`, `h` / `l`, `H` return to root, `L` local-only full subtree expand), `Fit ↔ 1:1` media zoom (`z`), `MediaLightbox` (`Z`), copy (`y` text, `Y` media, `Alt+y` URL), `StreamSelection` & offscreen `StreamScreenshot` (`Alt+s`, `P`, `Ctrl+Shift+p`, `Alt+Shift+p`), and regex in-page search (`/`).
- **19-Token Theming, Shared Card Layout Defaults, & Dual Toolkits**: 10 built-in `ThemePreset`s (`Dark`, `Light`, `CatppuccinMocha`, `TokyoNight`, `ArcDark`, `LightsOut`, `YotsubaB`, `Yotsuba`, `Tomorrow`, `Photon`) plus per-plugin `Custom` overrides, main Appearance defaults for card width mode, post card max/fixed width, and tight/fixed `CatalogGrid` layout with per-plugin overrides, running natively on `iced` (default), `egui` (`wgpu`), `egui-glow` (`glow`), or zero-GUI `--no-default-features` headless CLI builds.

## Building

```bash
# Build primary multi-plugin `scry` (default features: iced + chan + x + reddit + rss + hn + forum) -> ./target/release/scry
cargo build --release

# Build `scry` with modular plugin subsets or alternate GUI toolkits
cargo build --release --no-default-features --features "iced,chan,x"
cargo build --release --no-default-features --features "egui,chan,x,reddit,rss,hn,forum"
cargo build --release --no-default-features --features "egui-glow,chan,x,reddit,rss,hn,forum"

# Build `scry` with both Iced and egui compiled in (select at launch via `--toolkit iced|egui`)
cargo build --release --features egui

# Build zero-GUI headless CLI `scry`
cargo build --release --no-default-features --features "chan,x"

# Build standalone single-plugin `scry-chan` or `scry-x` (`iced` default, or `egui` / `egui-glow` / `--no-default-features`)
cargo build --release -p scry-chan
cargo build --release -p scry-x
cargo build --release -p scry-chan --no-default-features --features egui
cargo build --release -p scry-x --no-default-features --features egui-glow

# Build & package multi-OS release archives into ./release/ (`.tar.gz` for Linux/macOS, `.zip` for Windows + SHA256SUMS.txt)
# `scry` packages `chan,x,reddit,rss` (without `notes`); omit 3rd arg to build all OS targets supported on this host
./scripts/build.sh scry all all                   # scry (iced + egui), all host-supported OS targets
./scripts/build.sh scry all host                  # scry (iced + egui), current host OS/arch only
./scripts/build.sh scry all linux-x86_64          # scry (iced + egui), Linux x86_64
./scripts/build.sh scry all windows-x86_64        # scry (iced + egui), Windows x86_64 via cargo-xwin
# Multi-platform `scry` releases (linux-x86_64 iced/egui/egui-glow + AppImage, linux-aarch64 + AppImage, windows-x86_64, windows-aarch64, macos-aarch64, macos-x86_64) can also be triggered manually via `.github/workflows/release.yml` (`workflow_dispatch` on a `v*` tag).
```

## Running & CLI Usage

```bash
# Launch multi-plugin `scry` GUI (or forward URLs to running instance over IPC)
./target/release/scry
./target/release/scry https://boards.4chan.org/g/ https://8chan.moe/v/ https://x.com/explore https://www.reddit.com/r/rust/

# Headless `scry` CLI subcommands (`scry <subcommand>` / `scry <plugin_id> <subcommand>`)
./target/release/scry keybinds --png keybinds.png --all --theme tokyo-night
./target/release/scry screenshot https://www.reddit.com/r/rust/comments/1abcdef/example/ --width 960
./target/release/scry chan import-cookies --from-browser
./target/release/scry chan download https://boards.4chan.org/g/thread/110203754
./target/release/scry chan screenshot /g/110203754 --posts 110203754 --width 960
./target/release/scry x import-cookies --from-browser
./target/release/scry x download https://x.com/rustlang/status/1800000000000000000
./target/release/scry x screenshot https://x.com/rustlang/status/1800000000000000000 --width 960
./target/release/scry x trends "United States"
./target/release/scry x post "Hello from scry"
./target/release/scry reddit import-cookies --from-browser
./target/release/scry reddit download https://www.reddit.com/r/rust/comments/1abcdef/example/
./target/release/scry reddit screenshot https://www.reddit.com/r/rust/comments/1abcdef/example/ --width 960
./target/release/scry rss import-opml feeds.opml
./target/release/scry rss screenshot https://blog.rust-lang.org/feed.xml --width 960

# AgentBridge structured `--json` CLI & stdio MCP server
./target/release/scry fetch https://boards.4chan.org/g/catalog --json
./target/release/scry search "rust" --scope archive --json
./target/release/scry archive list --json
./target/release/scry export https://boards.4chan.org/g/thread/110203754 --format md
./target/release/scry save-media https://x.com/rustlang/status/1800000000000000000 --json
./target/release/scry tabs --json
./target/release/scry mcp

# Standalone `scry-chan` GUI & top-level CLI
./target/release/scry-chan
./target/release/scry-chan download https://boards.4chan.org/g/thread/110203754
./target/release/scry-chan screenshot /g/110203754 --posts 110203754 --mode all --width 960

# Standalone `scry-x` GUI & top-level CLI
./target/release/scry-x
./target/release/scry-x import-cookies --from-browser
./target/release/scry-x trends "United States"
```

## Tips

- `4:/g/catalog`, `8:/v/`, `x:rustlang`, `r:/r/rust`, or `rss:https://blog.rust-lang.org/feed.xml` (`rss://subscriptions`) use built-in (and user-editable) short protocols; `g+sci` opens a merged `MultiBoard`; `https://x.com/explore` opens regional X trends; `scry://settings` opens Settings inline in a tab; `scry://archive` (`Ctrl+Shift+a`) opens `ArchiveExplorer`.
- `Ctrl+Shift+k` opens `QuickSwitcher` to jump across open tabs, `Bookmark`s (`Ctrl+Shift+d`), `VisitHistory`, and `ThreadArchive`s; `Ctrl+Alt+f` searches full text across all open tabs; `Ctrl+Alt+u` jumps to the next unread/highlighted tab.
- `;` or `Ctrl+Shift+u` enters `HintMode` to jump to any visible link, quote, backlink, or catalog tile via keyboard labels (`Shift` = external browser / jump-to-post / catalog background, `Ctrl` = background child tab, `Alt` = copy URL).
- `Alt+o`, middle-click, or Ctrl-click opens a thread/post in a background child tab (blinks in the tab tree if already open).
- `Alt+t` (or `Ctrl+Shift+g`) opens a `Container` folder tab (`PluginMerged`, cross-plugin `UnifiedFeed`, or `FolderOverview`).
- `A` archives/unarchives the current thread/feed (`ThreadArchive`), `Alt+Shift+a` upgrades it to a `FullMediaArchive`, `S` / `Alt+Shift+s` exports focused media to `SavedMedia`, `Ctrl+e` opens its local folder, and `Z` opens the in-window `MediaLightbox`.
- `Alt+s` / `Ctrl+Alt+s` / `Alt+Shift+v` manages per-tab `StreamSelection`, and `P` / `Ctrl+Shift+p` / `Alt+Shift+p` captures chrome-free offscreen `StreamScreenshot`s across `ChanPlugin`, `XPlugin`, `RedditPlugin`, `RssPlugin`, `HnPlugin`, `ForumPlugin`, and `UnifiedFeed`.
- `j` / `k` selects next/prev post; `g` / `G` jumps to top/bottom; `{` / `}` (or `Shift+ArrowLeft` / `Shift+ArrowRight`) cycles multi-attachment media tiles (with sliding 4-tile paging for >4-image galleries across Reddit, UnifiedFeed, Chan, X, Forum, and RSS); numeric `CountPrefix` (`[N]j`/`k`, `[N]g`/`G`, `[N]e`/`z`/`Z`) repeats motions or targets 1-based items/attachments; `Ctrl+o` / `Ctrl+i` steps back/forward in the stream jump list; `y` / `Y` / `Alt+y` copies post text, media, or URL.
- In `ChanPlugin`: `c` / `C` expands/collapses nested replies, `J` / `K` steps through nested reply trees, `}` / `{` cycles multi-file post attachments (`Alt+e` expands all attachments on a post), `I` / `Alt+Shift+i` / `<` / `>` highlights, filters, and steps through `PosterId`s, `i` toggles images-only mode, `v` toggles gallery grid, `Alt+Shift+y` toggles `(You)`, and `q` / `a` opens Quick Reply.
- In `XPlugin`: `{` / `}` or `[N]e`/`z`/`Z` selects/expands media grid tiles, `v` toggles `Nested` vs `Flat` chronological conversation view, `Alt+u` / `Alt+Shift+u` opens the focused post's author profile (or click any `@handle` / use `HintMode`), `Alt+/` focuses the live `"Search X…"` toolbar input on `Search` and `Trends`, `f` likes, `s` bookmarks, `R` reposts/quotes, `Alt+Shift+t` opens the 467-WOEID trend location picker, and `a` / `q` / `Q` opens the X post composer (`Ctrl+Enter` submits).
- `/` opens the in-page regex search bar (`n` next match, `N` previous match); `F1` or `?` opens the live searchable `KeybindCheatSheet` overlay (with `Export PNG` and `Edit in Settings`); `Ctrl+l` focuses the URL bar; `Ctrl+,` opens Settings.

## Keyboard Shortcuts Reference

Press **`F1`** or **`?`** inside scry at any time for a live, searchable cheat sheet reflecting your active plugin and custom bindings (or export an image with `scry keybinds --png keybinds.png --all --theme tokyo-night`).

For the full searchable shortcut reference, see **[docs/KEYBINDS.md](docs/KEYBINDS.md)**.

## Known Limitations

- **Linux Wayland + `egui` close/hide-to-tray:** On native Wayland (e.g. Sway, Hyprland), `winit::Window::set_visible(false)` is a no-op and `eframe` exits when its root viewport closes, so `scry --toolkit egui` disables close/hide-to-tray on Wayland (`TrayHideStrategy::Unsupported`) to avoid trapping the window or swallowing compositor kill bindings (`mod+shift+q`). Use the default `iced` frontend for native Wayland close-to-tray, or run `WINIT_UNIX_BACKEND=x11 scry --toolkit egui` over XWayland.
- **Linux Wayland + `egui` detached auxiliary windows:** Closing a detached auxiliary window (e.g. Quick Reply) while the main window is occluded waits to destroy the OS window until the main window is refocused (upstream [emilk/egui#9296](https://github.com/emilk/egui/issues/9296) / [#9297](https://github.com/emilk/egui/pull/9297); unaffected on `iced` or X11/Windows/macOS).
- **Linux Wayland OS file drag-and-drop:** Dragging files from external file managers onto the window is not yet implemented in upstream `winit 0.30` ([rust-windowing/winit#1881](https://github.com/rust-windowing/winit/issues/1881)); use clipboard paste (`Ctrl+V` / Paste Image), the Browse button, or `WINIT_UNIX_BACKEND=x11`.
- **Headless offscreen screenshots (`egui-glow`):** Offscreen `egui` screenshots require the default `wgpu` backend (`egui-glow` builds return a capability diagnostic).
- **Unsigned macOS & Windows binaries:** Release builds for macOS (`aarch64` / `x86_64`) and Windows (`x86_64` / `aarch64`) are currently unsigned/un-notarized.

## License & Changelog

See [CHANGELOG.md](CHANGELOG.md) for release notes. This project is licensed under the [GNU General Public License v3.0 or later](LICENSE) (`GPL-3.0-or-later`).
