# Architecture & Data Models Specification

This document specifies the framework-agnostic domain model, unified three-tier `scry` shell runtime (`scry-core` → `scry-runtime` → `scry-<toolkit>`), `PluginCore` + `PluginView` plugin architecture, network engines, local filesystem & SQLite archives, toolkit-namespaced single-instance IPC, and CLI interfaces of `scry`, `scry-chan`, and `scry-x`. Everything in `crates/scry-core`, `crates/scry-runtime`, `crates/scry-plugin-chan/src/{model,core,cli.rs}`, `crates/scry-plugin-x/src/{model,client,core,cli.rs}`, and `crates/scry-plugin-notes/src/lib.rs` is pure Rust with **zero dependency on any GUI framework**.

---

## 1. Architectural Separation of Concerns (10-Crate Workspace)

To run both the primary multi-plugin `scry` browser shell and standalone single-plugin distributions (`scry-chan` and `scry-x`) across side-by-side pluggable UI frontends (`scry-iced` and `scry-egui`) with zero duplicated shell or plugin controller code, the workspace is organized into ten packages (see ADRs [`0001`](adr/0001-extract-scry-browser-shell.md) through [`0014`](adr/0014-byte-budgeted-media-residency-and-zero-copy-slices.md) under `docs/adr/`):

1. **Pure Browser Shell Data & Card Geometry (`crates/scry-core`):**
   - Zero GUI, OS/network, HTTP, or SQLite dependencies (`serde` + `serde_json` only).
   - Owns `TabId`, `WindowWorkspace<W, R>` (first-class multi-window domain container owning per-window `WorkspaceWindow<R>` (`TabTree<R>` + `WindowGeometry`), monotonic `next_tab_id`, regular + `#[serde(skip)]` private `ClosedTabEntry<R>` / `ClosedWindowEntry<R>` stacks, `ClosedHistorySlice<'a, R>`, `WorkspaceSession<R>` JSON persistence, `navigate_in_window`, `navigate_workspace`, `modify_tab`, `tear_off_subtree`, `move_subtree`, and `#[must_use] WorkspaceEffects<W, R>`), `PluginTabStore<S>` (generic per-tab plugin session store managing live `TabId -> S` state, privacy flags, automatic reset on non-matching route replacement vs preservation on `routes_match`, closed-tab/window stash & undo restore, history-cap eviction pruning, and `PrivateTab` teardown purge), `VirtualStream<SubKey>` + `VirtualStreamPlan` + `compute_virtual_stream_plan` (toolkit-free virtualized card-stream domain model owning `focused_idx`, optional intra-card `sub_focus: Option<SubKey>` with pre-order depth-first `j`/`k` and intra-card sibling `J`/`K` traversal, `StreamSelection` marked-card set & `SelectedOnly` filter state, `expanded_filter_stubs`, scroll metrics & deadband filtering, 16-item chunked two-slice window planning (`> 80` threshold) aligned with hydration index ranges, symmetrical viewport focus clamping, `StreamScrollTarget`, in-page search match stepping, and per-item `MediaExpansionMode` (`Thumbnail`, `Fit`, `FullResolution`) & tall-body expansion state), `InlineReplyTree` (recursive inline reply expansion tree up to depth 8 with DFS `J`/`K` stepping and `d` single-branch collapse), `StreamJumpList<SubKey>` (`MAX_STREAM_JUMPS = 100` storing `(item_key, sub_focus, scroll_y)`), `RichTextSpan<Link>` + `RichTextStyle` + `tokenize_entities` + `split_spans_with_match_ranges`, pure card & media-grid geometry math (`UniversalCardSpec` with `media_items: Vec<CardMediaSpec>`, `media_after_body: bool`, `CollapsedCardStubSpec`, `CardMediaSpec::Single` & `CardMediaSpec::Grid(CardMediaGridSpec)`, `CardMediaTileSpec`, `HeaderItemSpec`, `CardPadding`, `Size2D`, `CollapsibleMetrics`, `compute_collapsible_metrics`, `TextMeasurer` trait, `compute_universal_card_width`, and `compute_universal_card_geometry`), `AuthRecoveryState`, `AuthRecoveryKind`, & `AuthRecoveryAction`, `ScreenshotStorageMode` & `ScreenshotFilenameConfig`, `FeedFilterRule` & `FeedFilterAction`, `CardWidthMode` (`Tight`, `Fixed`, `Expand`), `ImageScalingMode` (`TiledCpu`, `DirectGpu`), origin-scoped `CookieStore` (`OriginCookieJar`, `StoredCookie`, `CookieClass` [`Access` vs `Account`], `CookieDomainSpec` with `allowed_cookie_names` and `consolidate_to_primary_domain`, `CookieImportSource` [`Auto`, `Browser`, `BrowserProfile`, `CustomDir`], ephemeral `#[serde(skip)]` `private_overlay` & `private_user_agents`, legacy flat `cookies.json` migration, and multi-format `Copy as cURL` / `Request Headers` / `Cookie-Editor` JSON / Netscape `cookies.txt` parsers), `RouteMeta`, `ShellTabKind<R>` (`Blank`, `Container`, `View(R)`), `ContainerViewMode` (`Auto`, `PluginMerged`, `UnifiedFeed`, `FolderOverview`), `FeedItem`, `TabBadge`, per-tab `RouteHistory<R>`, `NavAction<R>`, `TabTree<R>`, `TabSubtree<R>`, 19-token `CustomColors`, `ThemePreset`, `PluginThemeOverride`, `DockablePanelPrefs`, `ShellSettings` (including `default_user_agent`, `cookie_import_source`, `custom_media_player_command`, `yt_dlp_command`, `short_protocols`, `archive: ArchiveSettings`, `rolling_cache_dir_override`, global screenshot settings, and `unified_feed_filter_rules`), `RetentionPolicy` (`RollingWithArchived`, `ArchiveEverything`, `ArchivedOnly`), `ArchiveSettings`, `PluginArchiveOverride`, `ThreadArchiveState`, portable `SettingsBundle` (`version: 1`, strictly excluding `cookies.json`), `PluginCliSubcommand` & `format_shell_help`, `ExternalOpenRequest` (including `no_ipc`), `parse_shell_cli_args` (supporting `--no-ipc`, `--profile-dir`, and top-level `import-cookies` / `download` / `screenshot`), `TestSandbox`, and unified multi-key chord sequence types (`KeyModifiers`, `KeyPressInput`, `KeybindChord`, `KeybindSequence`, `KeybindScope`, `PluginKeybindSpec`, 50-action `default_stream_keybind_specs()`, `ShellCommand`, `CompiledSequenceMap<A>`, `CompiledKeybinds<C>`, `CompiledPluginKeybinds`, `CompiledScopedKeybinds`).

2. **Toolkit-Free Shell Runtime & `PluginCore` Host (`crates/scry-runtime`):**
   - Zero `iced`, `wgpu`, `tiny-skia`, `egui`, or `rfd` GUI dependencies (`scry-core`, `aes`, `cipher`, `dirs`, `hmac`, `image`, `pbkdf2`, `regex`, `rusqlite`, `serde`, `serde_json`, `sha1`, `sha2`, `tokio`, `tracing`).
   - Owns all toolkit-independent shell state, OS, IPC, settings, workspace, cookie-store, rate-limiting, media-decoding, verified I/O, text-matching, screenshot worker, and plugin orchestration services:
     - **`ShellCore`, `HostCapabilities`, & `chrome_models`:** Unified toolkit-free browser shell reducer (`boot` / `dispatch` / `frame` + `sandboxed` / `settle`) owning `WindowWorkspace`, `RuntimeRouter` (shared across `scry-iced` and `scry-egui`), `SettingsController` (including all 6 global settings sections projected via `SettingsSectionSpec`), `MediaStore`, `DockablePanel` placement/privacy, `UnifiedFeed` (including `FeedFilterRule` evaluation and offscreen `UnifiedFeedScreenshotJob` preparation preserving unexpanded `CollapseStub`s), automatic `PluginEvent::ContainerInputsChanged` `PluginMerged` synchronization whenever descendant tabs mutate or complete background loads, `ScreenshotWorkerPool`, `scry://settings` & `scry://unclaimed` system routes, and shared `Sidebar`/`Toolbar` `chrome_models`.
     - **`ShellProfile`, `PluginContext`, `ExternalMediaPlayer`, & `verified_io`:** Isolated XDG/sandboxed config, data, cache, and runtime socket resolution (`<app_id>-<toolkit_id>.sock` via `with_toolkit_id`, `apply_cli_open_request` honoring `--profile-dir` and `--no-ipc`), `persist_file_nonblocking`, `write_atomic_0600` (`0600` sibling-temp + flush + sync + size-verified atomic rename), `verify_media_payload` / `verify_attachment_payload` (`SniffedMediaFormat` magic-byte sniffing, HTML/JSON challenge rejection, and MD5/SHA-256 `ExpectedMediaDigest` verification), sandbox-aware `copy_png_to_system_clipboard`, `launch_external_url`, `open_local_folder`, `ExternalMediaPlayer` (`0700`/`0600` ephemeral `PrivateTab` staging purged on `AllPrivateClosed`), and `download_with_yt_dlp_blocking` (`0700` staging under `scry_core::test_temp_root()` when sandboxed, `0600` `cookies.txt` injection, and magic-byte verification).
     - **`CompiledTextMatcher` (`text_matcher`):** Pre-compiled `/regex/flags` + Unicode case-insensitive literal text matcher (`DEFAULT_REGEX_SIZE_LIMIT = 1 << 20`) with `find_ranges` byte-span extraction shared across `SearchBar`, `UnifiedFeed`, `ChanPlugin`, `XPlugin`, and `NotesPlugin`.
     - **Toolkit-Namespaced Single-Instance IPC (`ipc`):** `try_send_urls_to_running_instance`, `try_forward_for_profile`, `bind_ipc_listener`, and `bind_ipc_listener_for_profile`, scoping sockets per `(app_id, toolkit_id)` so `scry-iced.sock`, `scry-egui.sock`, `scry-chan-<toolkit>.sock`, and `scry-x-<toolkit>.sock` (or `--no-ipc` benchmark runs) operate concurrently without cross-contamination.
     - **`SharedCookieStore` & Local Browser SQLite Snapshot Importers (`cookies`):** Per-plugin thread-safe `SharedCookieStore` (`<plugin_data_dir>/cookies.json` atomic `0600` Unix writes via `write_atomic_0600`, `PluginCookieTarget`, transient challenge tracking, `clear_private_overlay()`) plus cross-platform Gecko (`Firefox`, `LibreWolf`, `Zen`, including `mozLz40` sessionstore recovery) and Chromium (`Chrome`, `Brave`, `Chromium`, `Edge`, `Vivaldi` with `v10`/`v11` PBKDF2-AES-128-CBC decryption across `Auto`, `Browser`, `BrowserProfile`, and `CustomDir`, DB `v24` SHA-256 host-digest stripping, newest-cookie `Auto` timestamp selection, and OS-coherent derived `User-Agent`s) read-only SQLite snapshot importers and unified `parse_import_cookies_cli_args` / `execute_import_cookies_cli_on_targets` strictly filtered to each plugin's declared `CookieDomainSpec`s.
     - **Shared Two-Lane `EndpointRateLimiter` (`rate_limiter`):** Reusable per-bucket rate limiter (`RequestPriority::Interactive` preempting `RequestPriority::Background`, configurable spacing intervals, concurrency semaphores, and HTTP `429` `Retry-After` / `x-rate-limit-reset` backoff) shared by `ChanPlugin` and `XPlugin`.
     - **`MediaStore`, `"scry-media-worker"`, & `ScreenshotWorkerPool` (`media`, `screenshot_pool`):** Owns zero-copy `Arc<[u8]>` `SharedPrivateBytes` & decoded RGBA buffers (`DecodedRgbaBuffer`, `RgbaTile`, `GifFrameRgba`), `(TabId, EphemeralMediaRole, is_private)` scoped ephemeral ownership, byte-budgeted `MediaResidencyPolicy` (`WarmLru` default `256 MiB` vs `EvictOnCollapse`) + `MediaPinScope` (`ViewportVisible` default vs `ActiveTabExpanded`) + isolated `64 MiB` thumbnail preview LRU, `drain_evicted_keys()` UI texture synchronization, `4`-frame streaming GIF ring (`STREAMING_GIF_RING_FRAMES = 4`), worker pixel scratch reuse, `MediaCacheEpoch` private-purge counters, `blur_rgba_box` sensitive thumbnail blurring, header-only dimension probing, `35ms` resize-coalesced `CatmullRom` physical-pixel `TiledRgbaImage` (`<= 2048px` wide, pruning superseded sizes per key), isolated `without_progressive_async()` offscreen screenshot capture scopes, and bounded background `OffscreenScreenshotRenderer` pools (`1..=2` workers).
     - **`PluginCore`, Declarative `SettingsSectionSpec<M>`, `PluginOutcome`, & `RuntimeRouter`:** `PluginCore` declares `Route`, `Settings`, `Message`, and pure toolkit-free `TabState: Default + Send + 'static` alongside 100% declarative `SettingsSectionSpec<M>` schemas, periodic `PluginTimerSpec` + `PluginWakeupSpec` subscriptions, and toolkit-free `PluginOutcome` effects (`PluginTask<M>` boxed futures, semantic `ScrollIntent` & `FocusCycleIntent` / `FocusTarget`, text/RGBA/file `ClipboardPayload`, `ClipboardReadRequest`, sandbox-safe `FileDialogRequest`, `PluginPanelAction`, and offscreen `PluginScreenshotRequest`). `RuntimeRouter` drives `PluginCore`s headlessly (including `RuntimeRouter::run_headless` and `RuntimeRouter::run_headless_standalone` for zero-GUI `--no-default-features` builds).

3. **Unified Iced Browser Shell & `PluginView` Kit (`crates/scry-iced`):**
   - Re-exports `scry-core` and `scry-runtime` and provides `BrowserShell` (`BrowserShell::run` & `BrowserShell::run_standalone`), `PluginView<C: PluginCore>` / `ViewPlugin<C, V>` / `ViewRouter`, `MediaCache`, `virtual_stream` (`VirtualStreamController`, `KeyedVirtualColumn`, `MeasuredLayoutCache`), `universal_card` (`UniversalCard`, `IcedTextMeasurer`), `rich_text` (`build_iced_rich_text_spans`, `render_rich_text_spans`, `link_yielding_click_area`), `media` (`CardMedia`, `CardMediaGrid`, `AspectFittedImage`), `auth_recovery` (`AuthRecoveryBanner`), `collapsible` (`CollapsibleContainer`), `selectable_text` (`HydratedBodyPool`, `build_selectable_body`), `settings_form` (`render_settings_section_spec`, `settings_path_row`), `dockable_panel`, `scroll_ops`, and `screenshot` (`tiny-skia` offscreen `UnifiedFeed` / stream rasterizer).

4. **Unified Immediate-Mode `eframe`/`egui` Browser Shell & `PluginView` Kit (`crates/scry-egui`):**
   - Zero `iced` or `http` image-loader dependencies (`default = ["wgpu"]`, optional `glow = ["eframe/glow"]`); re-exports `scry-core` and `scry-runtime` and provides `BrowserShell` (`BrowserShell::run` & `BrowserShell::run_standalone`), `PluginView<C: PluginCore>` / `ViewRouter`, `virtual_stream` (`EguiVirtualStreamState` over `egui_virtual_list::VirtualList` with mid-stream insertion scroll anchoring + `MiddleClickAutoScroll`), `rich_text` (`RichTextCache`, `build_rich_text_layout_job`, `Galley` `CharIndex` link hit-testing), `media` (trilinear-mipmapped `CardMedia`, `CardMediaGrid`, `PrivateMediaBytesLoader`), `auth_recovery` (`AuthRecoveryBanner`), `universal_card` (`UniversalCard` + `EguiTextMeasurer`), `settings_view` (`render_settings_section_spec`), `dockable_panel`, `scroll_ops`, and `screenshot` (`render_egui_offscreen_with_options` serialized headless `egui-wgpu` offscreen rasterizer).

5. **Feature-Gated Reference Starter Plugin (`crates/scry-plugin-notes`):**
   - Single Cargo crate (`default = ["iced"]`, optional `egui`): toolkit-free `NotesCore` (`NotesRoute`, `NotesSettings`, `SettingsSectionSpec`, `"quick_note"` scratchpad, `FeedItem` projection) paired with `NotesIcedView` and `NotesEguiView`.

6. **Feature-Gated Multi-Site Imageboard Plugin (`crates/scry-plugin-chan`):**
   - Single Cargo crate (`default = ["iced"]`, optional `egui`) implementing `ChanCore` (`pub type ChanPlugin = ChanCore;`, `TabState = model::session::TabSession`), `ChanIcedView`, and `ChanEguiView` across **`4chan`**, **`8chan.moe` (LynxChan 2.10 + Aleph)**, and user-defined `SiteRegistry` entries, with all imageboard integration suites colocated under `crates/scry-plugin-chan/tests/`:
   - **Toolkit-Free Domain, `ChanRepository`, CLI & Controller Layers (`src/model/`, `src/cli.rs`, `src/core/`):**
     - **Site-Qualified `ChanRepository` (`FourChan` + `LynxChan` Internal Dialect Seam):** `SiteId` (`"4chan"`, `"8chan.moe"`, custom sites), `BoardCode` vs `BoardTarget` (`Single` & `MultiBoard` `/{b1}+{b2}+.../` up to 10 boards plus `/overboard/` and `/sfw/`), `ThreadKey`, `YouPostMap`, `0..N` `PostAttachment`s per post with self-describing `MediaRef` handles, `FoolFuuka` `ExternalArchive` fallback for `"4chan"` and LynxChan `/archives.js` fallback for `"8chan.moe"`, `HTTP 200` `X-PoWBlock-Status: required` & Cloudflare `403`/`503` routing to `AuthRecoveryBanner`, site-partitioned `ArchiveStore` (`{storage_dir}/{site_id}/{board}/{YYYY-MM}/{thread_no}/`), and `archive.db` SQLite WAL index (`threads`, `user_posts`, `post_index` keyed by `(site, ...)`).
     - **Encapsulated `TabSession`, `PostDraft`, & `ChanCore`:** Pull-based `SessionRevisions`, `PostDraft` projecting per-site `SiteCapabilities` and `CaptchaPrompt` (`4chan` slider CAPTCHA + `8chan.moe` multipart `/*.js?json=1` posting/deletion), 6 declarative `ChanSettingsSection`s (`general`, `auth`, `storage`, `external_archives`, `screenshots`, `filters`), cross-site `Container` merged streams, `FeedItem` projection, and CLI `download`, `screenshot`, `import-cookies`, `rescan`, and `rebuild-db`.

7. **Feature-Gated Personal-Session X Plugin (`crates/scry-plugin-x`):**
   - Single Cargo crate (`default = ["iced"]`, optional `egui`) implementing `XCore` (`pub type XPlugin = XCore;`, `TabState = core::XTabState`), `XIcedView`, and `XEguiView` (see [`docs/adr/0012-x-plugin-web-session-graphql-and-cookie-auth.md`](adr/0012-x-plugin-web-session-graphql-and-cookie-auth.md) and [`docs/research/x-browsing-and-posting.md`](research/x-browsing-and-posting.md)):
   - **Toolkit-Free Domain, GraphQL Client, Two-Tier Store & CLI (`src/model/`, `src/client/`, `src/core/`, `src/cli.rs`):**
     - **`XRoute` & `XEndpoints`:** Claims `x.com`, `www.x.com`, `mobile.x.com`, `twitter.com`, `www.twitter.com`, and `mobile.twitter.com` across `ConversationThread { status_id, author_hint }`, `HomeTimeline { mode: ForYou | Following }`, `UserProfile { handle, tab: Posts | Replies | Media | Likes }`, `Search { query, tab: Top | Latest | Media }`, `Bookmarks`, `List { list_id }`, and `Trends { woeid, explore_tab: Option<ExploreCategory> }` (`ForYou`, `Trending`, `News`, `Sports`, `Entertainment`), leaving `t.co`, `api.x.com`, `pbs.twimg.com`, and `video.twimg.com` unclaimed as external/CDN hosts.
     - **`XCookieStore`, `x-client-transaction-id`, `GraphQlOpsRegistry`, & Unauthenticated Fallbacks:** Isolates `.x.com` `AccountCookie`s (`auth_token`, `ct0`, `kdt`, `twid`, `lang`) in `plugins/x/cookies.json` (`0600`), mirrors `ct0` rotations to `x-csrf-token`, withholds `cf_clearance` on GraphQL/upload calls and withholds all `.x.com` cookies on `twimg.com` media fetches, computes pure-Rust `x-client-transaction-id` headers, self-heals stale `400`/`404` GraphQL `queryId`/`features` bundles into `plugins/x/graphql_ops_cache.json`, trips a circuit breaker onto `AuthRecoveryBanner` on `401`/`403` (`226`/`326`/Cloudflare), and falls back in logged-out/`PrivateTab` sessions to SSR `__NEXT_DATA__` -> `cdn.syndication.twimg.com/tweet-result` -> Guest Token `TweetResultByRestId` for threads and Yahoo/X 467-WOEID `trends/place.json` / Explore tabs for regional trends.
     - **Two-Tier `XStore` (`x_store.db` WAL + `media/{thumbs,orig}/` + shared `<cache_dir>/rolling_cache/x/`):** Separates `RollingCache` (`pinned = 0`, bounded by configurable `rolling_max_age_days` [default `30`] and `rolling_max_size_mib` [default `2048`] via shared `scry-runtime::rolling_cache` 30s-throttled planner) from `ThreadArchive` (`pinned = 1`, never auto-evicted, preserving remotely deleted posts/media with `deleted = true` and `full_media_archived`), governed by `RetentionPolicy` (`RollingWithArchived`, `ArchiveEverything`, `ArchivedOnly`) and strictly bypassed (`SharedPrivateBytes` only) on `PrivateTab`s.
     - **Workspace Composer, Interactions & CLI:** Workspace-scoped `"x_composer"` `DockablePanel` (separate `normal` `draft.json` and ephemeral `private` draft lanes, 280-char weighted counter + `long_form` up to `25,000` chars, chunked `INIT`/`APPEND`/`FINALIZE`/`STATUS` media uploads with alt-text for up to 4 images or 1 GIF/MP4), optimistic `Like`/`Bookmark`/`Repost`/`Delete` GraphQL mutations, local `XFilterRule`s, and headless CLI `import-cookies`, `download`, `post`, and `trends`.

8. **Primary Multi-Plugin `scry` Browser Binary (Root `Cargo.toml` & `src/main.rs`):**
   - Root workspace binary package (`name = "scry"`, `default = ["iced", "chan", "notes", "x"]`, optional `egui` and `egui-glow`) unconditionally using `ShellProfile::multi_plugin("scry", "scry")`, resolving `--toolkit iced|egui` via `scry_runtime::resolve_process_launch_toolkit`, and launching `scry_iced::BrowserShell::run` (`scry-iced.sock`), `scry_egui::BrowserShell::run` (`scry-egui.sock`), or `RuntimeRouter::run_headless` in `--no-default-features` headless builds.

9. **Standalone `scry-chan` Binary (`crates/scry-chan`):**
   - Thin standalone single-plugin launcher (`default = ["iced"]`, optional `egui` and `egui-glow`) locked to `ChanPlugin` via `ShellProfile::standalone("scry-chan", "scry-chan").with_url_placeholder("Open /board/ or URL...")` and `BrowserShell::run_standalone` / `RuntimeRouter::run_headless_standalone`.

10. **Standalone `scry-x` Binary (`crates/scry-x`):**
    - Thin standalone single-plugin launcher (`default = ["iced"]`, optional `egui` and `egui-glow`) locked to `XPlugin` via `ShellProfile::standalone("scry-x", "scry-x").with_url_placeholder("Open x.com URL, @handle, or search...")` and `BrowserShell::run_standalone` / `RuntimeRouter::run_headless_standalone`.

---

## 2. Multi-Site Imageboard Engine (`scry-plugin-chan::model`)

### Built-In `SiteRegistry` (`4chan` & `8chan.moe` + Custom Sites)
| `SiteId` | Dialect | Primary / API Base | Media & Thumbnails | Fallback Archive |
| :--- | :--- | :--- | :--- | :--- |
| `"4chan"` | `FourChan` | `https://a.4cdn.org` | `https://i.4cdn.org/{board}/{tim}{ext}` & `{tim}s.jpg` | Configured `FoolFuuka` `ExternalArchiveProvider`s (`desuarchive.org`, `archive.4plebs.org`, `arch.b4k.dev`, `thebarchive.com`, `palanq.win`) |
| `"8chan.moe"` | `LynxChan` | `https://8chan.moe` (`/*.json` & multipart `/*.js?json=1`) | `https://8chan.moe/.media/{sha256}.{ext}` & extensionless `/.media/t_{sha256}` (magic-byte sniffed) | `8chan.moe/archives.js` |

### `ChanRoute` & Shorthand Target Parser
- `ChanRoute::Board { target: BoardTarget, page, site }`: Supports single boards (`/g/`, `8chan.moe/v/`) and progressive rate-limited `MultiBoard` fan-out (`/{b1}+{b2}+.../` up to 10 boards, plus `/overboard/` and `/sfw/`). Bare `/board/` shorthands resolve against `settings.default_site`.
- `ChanRoute::Catalog { target: BoardTarget, site }`: Single-board or `MultiBoard` catalog grid (`g/catalog`, `g+sci/catalog`, `8chan.moe/v/catalog`).
- `ChanRoute::Thread { board_code, thread_no, title, site }`: Matches `/g/110203754`, `https://boards.4chan.org/g/thread/110203754#p110203800`, `https://8chan.moe/v/res/12345.html#12350`, and enabled `FoolFuuka` thread/post URLs.
- `ChanRoute::Archive { site_filter: Option<SiteId>, board_code: Option<String> }`: Site- and board-filterable Local Archive Explorer (`archive`, `/g/archive`).

### Multi-Attachment `Post` & Uniform `{storage_dir}/{site_id}/{board}/` Layout
- Every `Post` owns `attachments: Vec<PostAttachment>` (`0..N` files per post: `0..=1` on `4chan`, `0..=5+` content-addressed SHA-256 attachments on `8chan.moe`) with self-describing `MediaRef` handles, plus `4chan` `ArchiveSubpost`s (`subnum > 0`) and `8chan.moe` rich markup spans (`==red header==`, `===blue===`, `[spoiler]`, `` `code` ``, `>>quote`s).
- Root imageboard archive layout (`{storage_dir}/`, migrated automatically from legacy single-site layouts):
  ```
  {storage_dir}/
  ├── archive.db                                       # Site-qualified SQLite WAL metadata index
  ├── flags/
  └── {site_id}/                                       # e.g. "4chan", "8chan.moe"
      └── {board}/
          ├── catalog.json
          └── {YYYY-MM}/
              ├── index/
              └── {thread_no}/
                  ├── thread.json                      # Preserves remotely deleted ghost posts (`deleted = Some(1)`)
                  ├── thumbnails/
                  └── {tim_or_sha256}{ext}
  ```

### `archive.db` Multi-Site SQLite Schema (`crates/scry-plugin-chan/src/model/db.rs`)
`threads` (`PRIMARY KEY (site, board, thread_no)`, including `op_media_md5`, `op_media_sha256`, and `is_fully_archived`), `user_posts` (`PRIMARY KEY (site, board, post_no)`), and `post_index` (`PRIMARY KEY (site, board, post_no)`). Legacy site-less tables are migrated atomically to `site = '4chan'` on open.

---

## 3. Personal-Session X Engine & Two-Tier SQLite Store (`scry-plugin-x`)

### Storage Layout (`<data_dir>/<profile>/plugins/x/`)
```
plugins/x/
├── cookies.json                 # Isolated .x.com CookieStore (0600 Unix permissions)
├── graphql_ops_cache.json       # Self-healed GraphQL queryId & feature-switch cache
├── woeid_locations_cache.json   # Cached 467-WOEID TrendLocation directory
├── draft.json                   # Normal-mode workspace composer draft (never written for PrivateTabs)
├── x_store.db                   # SQLite WAL two-tier RollingCache + ThreadArchive store
└── media/
    ├── thumbs/                  # Verified thumbnail images
    └── orig/                    # Verified :orig images & highest-bitrate .mp4 videos
```

### `x_store.db` Two-Tier SQLite Schema (`crates/scry-plugin-x/src/model/store.rs`)
- `posts (status_id INTEGER PRIMARY KEY, author_handle TEXT NOT NULL, created_at_unix INTEGER NOT NULL, ingested_at_unix INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0, deleted INTEGER NOT NULL DEFAULT 0, post_json TEXT NOT NULL)`
- `threads (focal_status_id INTEGER PRIMARY KEY, ingested_at_unix INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0, deleted INTEGER NOT NULL DEFAULT 0, thread_json TEXT NOT NULL)`
- `thread_posts (focal_status_id INTEGER NOT NULL, status_id INTEGER NOT NULL, PRIMARY KEY (focal_status_id, status_id))`
- `media_assets (media_id TEXT PRIMARY KEY, status_id INTEGER NOT NULL, thumb_rel_path TEXT, orig_rel_path TEXT, thumb_bytes INTEGER NOT NULL DEFAULT 0, orig_bytes INTEGER NOT NULL DEFAULT 0, updated_at_unix INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0)`
- `feed_views (route_key TEXT PRIMARY KEY, updated_at_unix INTEGER NOT NULL, profile_json TEXT, page_json TEXT NOT NULL)`

Unarchived `RollingCache` rows (`pinned = 0`) are pruned by age (`rolling_max_age_days`) and byte cap (`rolling_max_size_mib`) via `scry-runtime::rolling_cache` without touching `ThreadArchive` rows (`pinned = 1`), and re-fetching an archived thread merges incoming updates via `merge_thread_preserving_pinned_deleted` so remotely deleted posts/quotes remain readable locally (`deleted = true`).

---

## 4. Multi-Window Workspace, Profile Persistence, IPC & Private Tabs

- **Multi-Window Workspace (`WindowWorkspace<W, R>` & `ShellCore`):** Owns per-window `TabTree<R>` + `WindowGeometry`, monotonic `TabId`s, regular and `#[serde(skip)]` private closed-tab/window stacks (`MAX_CLOSED_TABS = 100`, `MAX_CLOSED_WINDOWS = 100`), per-tab `RouteHistory<R>` (`MAX_ROUTE_HISTORY = 50`), and live `PluginTopology::descendant_routes` for `Container` tabs (`PluginMerged`, cross-plugin `UnifiedFeed`, `FolderOverview`).
- **Profile Layout & Toolkit-Namespaced IPC (`scry_runtime::profile` & `ipc`):**
  - Config: `<config_dir>/<profile>/shell.json` and `<config_dir>/<profile>/plugins/{chan,notes,x}.json` (`profile` is `scry`, `scry-chan`, or `scry-x`).
  - Data: `<data_dir>/<profile>/tab_tree_session.json` and `<data_dir>/<profile>/plugins/{chan,notes,x}/`.
  - IPC Socket: `<runtime_dir>/<app_id>/<app_id>-<toolkit_id>.sock` (`--toolkit iced|egui`, `--no-ipc` disables forwarding and binding, unclaimed CLI/IPC URLs open `scry://unclaimed` unless `fallback_browser_command` is set).
- **Private Tabs & Private Windows (`is_private = true`):**
  - Opened via `Ctrl+Alt+t` / `Ctrl+Alt+n` or CLI `-p` / `--private-tab`; prefixed with `🕶️`.
  - Bypasses `ArchiveStore`, `XStore` (`x_store.db` & `draft.json`), and `tab_tree_session.json`; withholds `AccountCookie`s unless `ShellSettings::use_account_cookies_in_private_tabs` is enabled; stores ephemeral media in `SharedPrivateBytes` (`private://` URIs in `egui`); and purges all private overlays, stashed tabs, in-flight private screenshots, and textures on `AllPrivateClosed`.

---

## 5. Command-Line Interface (`src/main.rs`, `crates/scry-chan`, & `crates/scry-x`)

- **GUI & Single-Instance Tab Open:**
  - `scry [flags] [url...]` / `scry-chan [flags] [url...]` / `scry-x [flags] [url...]`: Supports `--toolkit <iced|egui>`, `-p` / `--private` / `--private-window`, `--private-tab`, `--background` / `--bg`, `-n` / `--new-window`, `--no-ipc`, and `--profile-dir <DIR>`.
- **Top-Level Multi-Plugin `scry` Subcommands (`scry <subcommand>`):**
  - `scry import-cookies [--from-browser [<BROWSER[:PROFILE]|DIR>]] [--file <FILE>] [--raw <INPUT>] [--domain <DOMAIN>] [<INPUT>]`: Imports cookies across enabled plugins (strictly enforcing each plugin's declared `CookieDomainSpec` allowlists and primary-domain consolidation, resolving bare `--from-browser` to `CookieImportSource::Auto`).
  - `scry download <URL> [ARGS...]`: Dispatches `<URL>` to the first enabled plugin whose `PluginCore::claims_cli_url` claims it (including custom `ChanSite`/`ExternalArchiveProvider` entries in `chan.json` and custom `web_origin` in `x.json`).
  - `scry screenshot <URL> [--posts <IDS>] [--width <PX>] [--expand-images] [-o <PATH>] [--clipboard]`: Dispatches `<URL>` to the claiming plugin's headless offscreen renderer (`tiny-skia` under `--toolkit iced` or `egui-wgpu` under `--toolkit egui`).
- **Headless Plugin Subcommands (`scry <plugin_id> <subcommand>`, `scry-chan <subcommand>`, or `scry-x <subcommand>`):**
  - **`chan` (`ChanPlugin` in `scry chan ...` and top-level in `scry-chan`):**
    - `download <TARGET> [-c <FILE>] [-d <DIR>]`
    - `screenshot <TARGET> [--posts <IDS>] [--mode <all|images|gallery|selected>] [--width <PX>] [--expand-images] [-o <PATH>] [--clipboard] [-c <FILE>] [-d <DIR>]`
    - `import-cookies [--from-browser [<BROWSER[:PROFILE]|DIR>]] [--file <FILE>] [--raw <INPUT>] [--domain <DOMAIN>] [<INPUT>]`
    - `rescan [--rebuild] [-c <FILE>] [-d <DIR>]` / `rebuild-db`
  - **`x` (`XPlugin` in `scry x ...` and top-level in `scry-x`):**
    - `import-cookies [--from-browser [<BROWSER[:PROFILE]|DIR>]] [--file <FILE>] [--raw <INPUT>] [--domain <DOMAIN>] [<INPUT>]`: Imports `.x.com` session cookies into `plugins/x/cookies.json`.
    - `download <URL>`: Expands reply cursors (when authenticated) and archives an X `ConversationThread` plus verified `:orig` images and highest-bitrate `.mp4` videos (with `yt-dlp` fallback) into `ThreadArchive`.
    - `screenshot <TARGET> [--posts <IDS>] [--width <PX>] [--expand-images] [-o <PATH>] [--clipboard]`: Renders an offscreen PNG `StreamScreenshot` of an X thread, timeline, profile, search, list, or trends route via `scry-iced` (`tiny-skia`) or `scry-egui` (`egui-wgpu`).
    - `post [--reply-to <URL|ID>] [--quote <URL|ID>] [--media <FILE>...] [--alt <TEXT>...] [--long-form] [<TEXT>]`: Publishes a new X post, reply, or quote post with chunked media uploads.
    - `trends [<LOCATION_OR_WOEID>]`: Fetches regional trending topics across X's 467 WOEID `TrendLocation`s.
