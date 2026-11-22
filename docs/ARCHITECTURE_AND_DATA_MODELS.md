# Architecture & Data Models Specification

This document specifies the framework-agnostic domain model, unified three-tier `bough` shell runtime (`bough-core` → `bough-runtime` → `bough-<toolkit>`), `PluginCore` + `PluginView` plugin architecture, network engine, local filesystem archive structure, SQLite schema, toolkit-namespaced single-instance IPC, and CLI interface of `bough` and `rschan`. Everything in `crates/bough-core`, `crates/bough-runtime`, `crates/bough-plugin-chan/src/{model,core,cli.rs}`, and `crates/bough-plugin-notes/src/lib.rs` is pure Rust with **zero dependency on any GUI framework**.

---

## 1. Architectural Separation of Concerns (8-Crate Workspace)

To run both the multi-plugin `bough` browser shell and standalone single-plugin distributions like `rschan` across side-by-side pluggable UI frontends (`bough-iced` and `bough-egui`) with zero duplicated shell or plugin controller code, the workspace is organized into eight crates (see [`docs/adr/0001-extract-bough-browser-shell.md`](adr/0001-extract-bough-browser-shell.md), [`docs/adr/0002-unified-plugin-shell-and-standalone-profiles.md`](adr/0002-unified-plugin-shell-and-standalone-profiles.md), [`docs/adr/0003-deepen-view-plugin-and-bough-plugin-kit.md`](adr/0003-deepen-view-plugin-and-bough-plugin-kit.md), [`docs/adr/0004-virtual-stream-and-universal-card.md`](adr/0004-virtual-stream-and-universal-card.md), [`docs/adr/0005-decouple-plugin-core-and-bough-runtime.md`](adr/0005-decouple-plugin-core-and-bough-runtime.md), [`docs/adr/0006-idiomatic-egui-frontend-for-side-by-side-evaluation.md`](adr/0006-idiomatic-egui-frontend-for-side-by-side-evaluation.md), [`docs/adr/0007-external-archives-and-cross-thread-resolution.md`](adr/0007-external-archives-and-cross-thread-resolution.md), and [`docs/adr/0008-origin-scoped-cookie-store-and-cloudflare-clearance.md`](adr/0008-origin-scoped-cookie-store-and-cloudflare-clearance.md)):

1. **Pure Browser Shell Data & Card Geometry (`crates/bough-core`):**
   - Zero GUI, OS/network, HTTP, or SQLite dependencies (`serde` + `serde_json` only).
   - Owns `TabId`, `WindowWorkspace<W, R>` (first-class multi-window domain container owning per-window `WorkspaceWindow<R>` (`TabTree<R>` + `WindowGeometry`), monotonic `next_tab_id`, regular + `#[serde(skip)]` private `ClosedTabEntry<R>` / `ClosedWindowEntry<R>` stacks, `ClosedHistorySlice<'a, R>`, `WorkspaceSession<R>` JSON persistence, `navigate_in_window`, `navigate_workspace`, `modify_tab`, `tear_off_subtree`, `move_subtree`, and `#[must_use] WorkspaceEffects<W, R>`), `PluginTabStore<S>` (generic per-tab plugin session store managing live `TabId -> S` state, privacy flags, automatic reset on non-matching route replacement vs preservation on `routes_match`, closed-tab/window stash & undo restore, history-cap eviction pruning, and `PrivateTab` teardown purge), `VirtualStream<SubKey>` + `VirtualStreamPlan` + `compute_virtual_stream_plan` (toolkit-free virtualized card-stream domain model owning `focused_idx`, optional intra-card `sub_focus: Option<SubKey>` with pre-order depth-first `j`/`k` and intra-card sibling `J`/`K` traversal, scroll metrics & deadband filtering, 16-item chunked two-slice window planning (`> 80` threshold) aligned with hydration index ranges, symmetrical viewport focus clamping, `StreamScrollTarget`, in-page search match stepping, and per-item `MediaExpansionMode` (`Thumbnail`, `Fit`, `FullResolution`) & tall-body expansion state), pure card geometry math (`UniversalCardSpec`, `CardMediaSpec`, `HeaderItemSpec`, `CardPadding`, `Size2D`, `CollapsibleMetrics`, `compute_collapsible_metrics`, `TextMeasurer` trait, `compute_universal_card_width`, and `compute_universal_card_geometry` using exact shaped text via `Some(&dyn TextMeasurer)` or deterministic character-width fallback via `None`), `CardWidthMode` (`Tight`, `Fixed`, `Expand`), `ImageScalingMode` (`TiledCpu`, `DirectGpu`), origin-scoped `CookieStore` (`OriginCookieJar`, `StoredCookie`, `CookieClass` [`Access` vs `Account`], `CookieDomainSpec` with `default_bare_cookie_name`, ephemeral `#[serde(skip)]` `private_overlay` & `private_user_agents`, legacy flat `cookies.json` migration, and multi-format `Copy as cURL` / `Request Headers` / `Cookie-Editor` JSON / Netscape `cookies.txt` parsers), `RouteMeta`, `ShellTabKind<R>` (`Blank`, `Container`, `View(R)`), `ContainerViewMode` (`Auto`, `PluginMerged`, `UnifiedFeed`, `FolderOverview`), `FeedItem`, `TabBadge`, per-tab `RouteHistory<R>`, `NavAction<R>`, `TabTree<R>`, `TabSubtree<R>`, 19-token `CustomColors`, `ThemePreset`, `PluginThemeOverride`, `DockablePanelPrefs`, `ShellSettings` (including `default_user_agent` and `use_account_cookies_in_private_tabs`), portable `SettingsBundle` (`version: 1`, strictly excluding `cookies.json`), `PluginCliSubcommand` & `format_shell_help`, `ExternalOpenRequest` (including `no_ipc`), `parse_shell_cli_args` (supporting `--no-ipc` and `--profile-dir`), and unified multi-key chord sequence types (`KeyModifiers`, `KeyPressInput`, `KeybindChord`, `KeybindSequence`, `PluginKeybindSpec`, `default_stream_keybind_specs()`, `ShellCommand`, `CompiledSequenceMap<A>`, `CompiledKeybinds<C>`, `CompiledPluginKeybinds`).

2. **Toolkit-Free Shell Runtime & `PluginCore` Host (`crates/bough-runtime`):**
   - Zero `iced`, `wgpu`, `tiny-skia`, `egui`, or `rfd` GUI dependencies (`bough-core`, `aes`, `cipher`, `dirs`, `hmac`, `image`, `pbkdf2`, `rusqlite`, `serde`, `serde_json`, `sha1`, `sha2`, `tokio`, `tracing`).
   - Owns all toolkit-independent OS, IPC, settings, workspace, cookie-store, media-decoding, and plugin orchestration services:
     - **`ShellProfile` & `PluginContext`:** Isolated XDG/sandboxed config, data, cache, and runtime socket resolution (`<app_id>-<toolkit_id>.sock` via `with_toolkit_id`, `apply_cli_open_request` honoring `--profile-dir` and `--no-ipc`), `persist_file_nonblocking`, `launch_external_url`, `open_local_folder`, and `ExternalMediaPlayer`.
     - **Toolkit-Namespaced Single-Instance IPC (`ipc`):** `try_send_urls_to_running_instance`, `try_forward_for_profile`, `bind_ipc_listener`, and `bind_ipc_listener_for_profile`, scoping sockets per `(app_id, toolkit_id)` so `bough-iced.sock` and `bough-egui.sock` (or `--no-ipc` benchmark runs) operate concurrently over the same `shell.json`, `plugins/*.json`, `tab_tree_session.json`, and `ArchiveStore`.
     - **`SharedCookieStore` & Local Browser SQLite Snapshot Importers (`cookies`):** Per-plugin thread-safe `SharedCookieStore` (`<plugin_data_dir>/cookies.json` atomic `0600` Unix writes, `PluginCookieTarget`, transient Cloudflare challenge tracking, `clear_private_overlay()`) plus cross-platform Gecko (`Firefox`, `LibreWolf`, `Zen`) and Chromium (`Chrome`, `Brave`, `Chromium` with `v10`/`v11` PBKDF2-AES-128-CBC decryption, DB `v24` SHA-256 host-digest stripping, and OS-coherent derived `User-Agent`s) read-only SQLite snapshot importers strictly filtered to each plugin's declared `CookieDomainSpec`s.
     - **`RuntimeWindowId`, `ShellWorkspace`, & `SettingsController`:** `ShellWorkspace = WindowWorkspace<RuntimeWindowId, PluginRoute>` (`PluginRoute` caching `OnceLock<Arc<dyn Any + Send + Sync>>`), `SettingsController` (`SettingsPluginHost`, two-stage relocated `shell.json` bootstrap, `SettingsBundle` export/import, `PrivacyCookiesViewModel` multi-plugin cookie & `User-Agent` inspector, keybind & color draft validation, factory resets).
     - **`MediaStore` & `"bough-media-worker"` (`media`):** Owns `SharedPrivateBytes`, `MediaCacheEpoch` private-purge counters, header-only dimension probing, `MAX_SYNC_RGBA_PIXELS` (`512_000`) preview buffers, `GifAnimation` RGBA frame decoding, `35ms` resize-coalesced `CatmullRom` physical-pixel `TiledRgbaImage` (`<= 2048px` wide) slicing, `wait_for_background_idle`, and `Arc<tokio::sync::Notify>` completion wakeups.
     - **`PluginCore`, Declarative `SettingsSectionSpec<M>`, `PluginOutcome`, & `RuntimeRouter`:** `PluginCore` declares `Route`, `Settings`, `Message`, and pure toolkit-free `TabState: Default + Send + 'static` alongside 100% declarative `SettingsSectionSpec<M>` schemas (`Toggle`, `TextInput`, `InputRow`, `Stepper`, `SegmentedChoices`, `PathRow`, `TextArea`, `StatusBadges`, `InfoCallout`, `ButtonRow`), periodic `PluginTimerSpec` + `PluginWakeupSpec` subscriptions, and toolkit-free `PluginOutcome` effects (`PluginTask<M>` boxed futures, semantic `ScrollIntent` & `FocusCycleIntent` / `FocusTarget`, text/RGBA/file `ClipboardPayload`, `ClipboardReadRequest`, sandbox-safe `FileDialogRequest`, and offscreen `PluginScreenshotRequest`). `RuntimeRouter` drives `PluginCore`s headlessly (including `RuntimeRouter::run_headless` / `dispatch_headless_cli_args` for zero-GUI `--no-default-features` builds).

3. **Unified Iced Browser Shell & `PluginView` Kit (`crates/bough-iced`):**
   - Re-exports `bough-core` and `bough-runtime` and provides:
     - **`BrowserShell` & `BrowserShell::run(profile, build_router)`:** Multi-window Iced daemon entrypoint setting `.with_toolkit_id("iced")`, mapping `iced::window::Id <-> RuntimeWindowId` bijectively via `WindowIdBijection`, wrapping `MediaStore` inside `MediaCache` (lazily materializing `(MediaKey, MediaCacheEpoch)`-keyed `image::Handle`s and `DirectGpu` GPU allocations), executing `ScrollIntent`, `FocusCycleIntent`, `ClipboardPayload`, `ClipboardReadRequest`, `rfd` `FileDialogRequest` (no-op when `is_sandboxed`), and `PluginScreenshotRequest` effects, and hosting `SettingsWindow`, `bough://settings` `SettingsTab`, `Sidebar`, `Toolbar`, `PageLayout`, `SearchBar`, and `UnifiedFeed`.
     - **`PluginView<C: PluginCore>`, `ViewPlugin<C, V>`, & `ViewRouter`:** `ViewRouter` exclusively hosts `ViewPlugin<C, V>` `(PluginCore, PluginView)` pairs. `PluginView<C>` requires only `view(...) -> Element<'a, ViewEvent<C::Message, Self::ViewMessage>>` and provides default fallbacks for `view_container`, `view_panel`, `render_screenshot`, `visual_subscription`, `on_core_outcome`, `TabId`-keyed presentation cache cleanup hooks (`on_tab_stashed`, `on_tab_closed`, `on_tab_reset`, `on_prune_closed`, `on_all_private_closed`), and `unimplemented_route_placeholder`, while `ViewRouter` renders every plugin's `SettingsSectionSpec` automatically (synchronizing internal `text_editor::Content` buffers for `SettingsControlSpec::TextArea`).
     - **Reusable Iced Widget Modules:** `virtual_stream` (`VirtualStreamController`, `KeyedVirtualColumn`, `MeasuredLayoutCache`), `universal_card` (`UniversalCard`, `IcedTextMeasurer`), `collapsible` (`CollapsibleContainer`), `selectable_text` (`HydratedBodyPool`, `build_selectable_body`), `settings_form` (`render_settings_section_spec`, `settings_path_row`), `dockable_panel`, `media` (`CardMedia`, `AspectFittedImage`), and `scroll_ops` (`execute_scroll_intents`, `find_bounds`, `find_expanded_media_bounds`, `scroll_into_view`).

4. **Unified Immediate-Mode `eframe`/`egui` Browser Shell & `PluginView` Kit (`crates/bough-egui`):**
   - Zero `iced` or `http` image-loader dependencies (`default = ["wgpu"]` enabling `eframe/wgpu` + `egui-wgpu` + `wgpu` + `pollster`, plus optional `glow = ["eframe/glow"]`); re-exports `bough-core` and `bough-runtime` and provides:
     - **`BrowserShell` & `BrowserShell::run(profile, build_router)`:** Immediate-mode `eframe::App` (`0.37`) desktop entrypoint setting `.with_toolkit_id("egui")` (`<app>-egui.sock`), driving `PluginTask`s, timers, wakeups, `arboard` OS clipboard / sandbox clipboard, `rfd` file dialogs, and IPC over a Tokio `mpsc` bridge (`ctx.request_repaint()`), and rendering secondary windows, `PrivateWindow`s, `SettingsWindow`, and detached `DockablePanel`s via `ctx.show_viewport_immediate` (with embedded viewport fallback in headless `ctx.run_ui` tests).
     - **`PluginView<C: PluginCore>` & `ViewRouter`:** Wraps `RuntimeRouter` directly alongside `Box<dyn ErasedEguiPluginView>`, passing `&mut self` to `PluginView::ui` so immediate-mode `VirtualList` and transient caches update inline without message roundtrips.
     - **Reusable `egui` Modules:** `virtual_stream` (`EguiVirtualStreamState` over `egui_virtual_list::VirtualList` + `MiddleClickAutoScroll`), `media` (`CardMedia` with hardware trilinear mipmaps + `PrivateMediaBytesLoader` serving `private://` URIs from `SharedPrivateBytes` and purging via `ctx.forget_image`), `universal_card` (`UniversalCard` + `EguiTextMeasurer`), `settings_view` (`render_settings_section_spec` for all 10 `SettingsControlSpec<M>` variants + global shell Appearance/Keybindings/Privacy/Plugins/Backup), `dockable_panel`, `scroll_ops`, and `screenshot` (`render_egui_offscreen_with_options` headless `egui-wgpu` offscreen rasterizer with vertical tile stitching across `max_texture_dimension_2d`).

5. **Feature-Gated Reference Starter Plugin (`crates/bough-plugin-notes`):**
   - Single Cargo crate (`default = ["iced"]`, `iced = ["dep:bough-iced", "dep:iced"]`, `egui = ["dep:bough-egui", "dep:egui"]`): always-compiled toolkit-free `NotesCore` (`impl PluginCore`, `TabState = NoteTabState`, `NotesRoute`, `NotesSettings`, `SettingsSectionSpec`, `ScrollIntent` emission on `g g`/`G` and search stepping, `"quick_note"` scratchpad state, `FeedItem` projection) paired under `#[cfg(feature = "iced")]` with `NotesIcedView` and under `#[cfg(feature = "egui")]` with `NotesEguiView`.

6. **Feature-Gated Imageboard Plugin (`crates/bough-plugin-chan`):**
   - Single Cargo crate (`default = ["iced"]`, `iced = ["dep:bough-iced", "dep:iced"]`, `egui = ["dep:bough-egui", "dep:egui", "dep:egui_virtual_list"]`) implementing `ChanCore` (`pub type ChanPlugin = ChanCore;`, `impl PluginCore` with `TabState = model::session::TabSession`), optional `#[cfg(feature = "iced")]` `ChanIcedView`, and optional `#[cfg(feature = "egui")]` `ChanEguiView`:
   - **Toolkit-Free Domain, CLI & Controller Layers (`src/model/`, `src/cli.rs`, `src/core/`):**
     - **API, External Archive, Rate Limiter & SQLite Engine (`model::api`, `model::archive_store`, `model::db`, `model::cookie_store`):** `ChanSite`, `ExternalArchiveProvider` (`FoolFuuka` JSON API adapter, 4chan X `archives.json` importer, warm/cold `404` recovery, and cross-thread/deadlink post resolution), two-lane per-origin `RateLimiter` (`RequestPriority::Interactive` vs `Background`, separate `ChanSite` and per-domain `ExternalArchive` spacing buckets + media concurrency semaphores), `ChanClient` conditional-GET pipeline (attaching RFC 6265 domain-isolated cookies + per-domain bound `User-Agent`, forwarding archive `User-Agent` + `Referer` to external media CDNs without leaking cookies, and surfacing `ApiError::CloudflareChallenge` / `ChanTaskError::CloudflareChallenge`), `ArchiveStore`, `archive.db` SQLite index (`threads`, `user_posts`, and `post_index`), and `ChanCookieStore` (`SharedCookieStore` wrapper over `plugins/chan/cookies.json` with `0600` Unix permissions).
     - **Pure `TabSession`, Draft, Settings & `ChanCore` (`model::session`, `model::draft`, `model::settings`, `core`):** Pure toolkit-free `TabSession` stored directly in `PluginTabStore<TabSession>` (including recursive local and inline cross-thread quote expansion), `ChanSettingsState<String>` + declarative `chan_settings_section_spec` for all 6 `ChanSettingsSection`s (`general`, `auth`, `storage`, `external_archives`, `screenshots`, `filters`), `ChanCore` URL routing, `AppCommand` keybind handling, `PluginTask` async fetches/downloads/posts/deletions/Pass login, `ScrollIntent` / `FocusCycleIntent` / `ClipboardPayload` / `ClipboardReadRequest` / `FileDialogRequest` / `PluginScreenshotRequest` emission, `TabBadge` rollups, `Container` merged stream coordination, `FeedItem` projection, and headless CLI `download`, `rescan`, and `rebuild-db` (with `screenshot` routing to `iced` or `egui` offscreen rasterizers according to `ctx.toolkit_id` and enabled features, or returning `NO_UI_RENDERER_SCREENSHOT_ERROR` under `--no-default-features`).
   - **Iced View Layer (`#[cfg(feature = "iced")] src/gui/`):** `ChanIcedView` owning `TabId`-keyed `ChanViewCaches` (`ChanBodyPool`, `draft_comment_content`, `MeasuredLayoutCache`, `QuickReplyComposerCache`) purged on tab close/reset and `PrivateTab` teardown, two-phase `scroll_ops` execution of `ScrollIntent`s (preserving `<= 1` `RedrawRequested` per frame), GIF `AnimationTick` `visual_subscription`, `BoardView`, `CatalogView`, `ThreadView`, `ContainerMergedView`, `ArchiveView`, `QuickReplyPanel`, and headless `tiny-skia` `PostScreenshot` rasterization.
   - **Egui View Layer (`#[cfg(feature = "egui")] src/egui_view/`):** `ChanEguiView` owning `TabId`-keyed `ChanEguiTabCache` (`EguiVirtualStreamState` / `VirtualList`, `LayoutJob` galley caches) purged on tab close/reset and `PrivateTab` teardown, native selectable `egui::Label` `LayoutJob` comments with char-index galley cursor hit-testing for `>>quote`s and URLs, `Board`, `Catalog`, `PostStream` (`Thread` & `PluginMerged` `Container` across `All`, `ImagesOnly`, `SelectedOnly`, `Gallery`), `Archive`, `QuickReplyPanel` (with interactive `egui::Painter` multi-layer CAPTCHA puzzle slider & delete-confirmation bar), and headless `wgpu` offscreen `PostScreenshot` rasterization (`egui_view::screenshot`).

7. **Multi-Plugin Shell Binary (`crates/bough`):**
   - Feature-gated launcher (`default = ["iced", "chan", "notes"]`, optional `egui` and `egui-glow`) resolving `--toolkit iced|egui` via `bough_runtime::resolve_launch_toolkit`, launching `bough_iced::BrowserShell::run` (`bough-iced.sock`), `bough_egui::BrowserShell::run` (`bough-egui.sock`), or `RuntimeRouter::run_headless` in `--no-default-features` headless builds.

8. **Standalone `rschan` Binary & Re-Export Crate (Root `Cargo.toml`, `src/main.rs`, `src/lib.rs`):**
   - Feature-gated standalone launcher (`default = ["iced"]`, optional `egui` and `egui-glow`) resolving `--toolkit iced|egui` via `bough_runtime::resolve_launch_toolkit` and launching `bough_iced::BrowserShell::run` (`rschan-iced.sock`), `bough_egui::BrowserShell::run` (`rschan-egui.sock`), or `RuntimeRouter::run_headless`, plus `src/lib.rs` re-exports (`bough_core`, `bough_runtime`, `#[cfg(feature = "iced")] bough_iced`, `#[cfg(any(feature = "egui", feature = "egui-glow"))] bough_egui`, `bough_plugin_chan::*`).

---

## 2. Multi-Site Endpoint Engine (`model::api::endpoint`)

### `ChanSite` Configuration
| Field | Default (4chan) | Purpose |
| :--- | :--- | :--- |
| `name` | `"4chan"` | Human-readable site identifier |
| `api_base` | `"https://a.4cdn.org"` | Base URL for JSON API endpoints |
| `image_base` | `"https://i.4cdn.org"` | Base URL for full media & thumbnails |
| `static_base` | `"https://s.4cdn.org"` | Base URL for flags & spoiler placeholders |

### Endpoint Templates
- **Boards List:** `{api_base}/boards.json`
- **Catalog:** `{api_base}/{board}/catalog.json`
- **Threads List:** `{api_base}/{board}/threads.json`
- **Board Index Page:** `{api_base}/{board}/{page}.json` (`1`-indexed: page 1 is `1.json`)
- **Thread:** `{api_base}/{board}/thread/{thread_no}.json`
- **Board Archive IDs:** `{api_base}/{board}/archive.json`
- **Original Media:** `{image_base}/{board}/{tim}{ext}` (e.g. `1700000000000.webm`)
- **Thumbnail:** `{image_base}/{board}/{tim}s.jpg`
- **Country Flag:** `{static_base}/image/country/{country_code_lower}.gif`
- **Spoiler Image:** `{static_base}/image/spoiler.png` (or `spoiler-{custom_spoiler}.png`)

### URL & Shorthand Target Parser (`parse_target_url_with_post_and_archives`)
Parses user input from the URL bar, IPC, or CLI (recognizing `ChanSite` hosts plus enabled `ExternalArchiveProvider` `domain` and `base_url` hosts) into a `(ParsedTarget, Option<u64>)` target + optional `#p<post_no>` / `#q<post_no>` / `#<post_no>[,<subnum>]` fragment post key:
- `ParsedTarget::Archive { board_code: Option<String> }`:
  - Matches `archive`, `/archive`, `archive/g`, `/g/archive` (never claimed on external archive hosts).
- `ParsedTarget::Catalog { board_code: String }`:
  - Matches `/g/catalog`, `g/catalog`, `https://boards.4chan.org/g/catalog`.
- `ParsedTarget::Thread { board_code: String, thread_no: u64 }`:
  - Matches `/g/110203754`, `g/110203754`, `/g/thread/110203754`, `https://boards.4chan.org/g/thread/110203754#p110203754`, and enabled FoolFuuka thread URLs such as `https://desuarchive.org/g/thread/110203754/#110203800`.
- `ParsedTarget::ArchivePost { board_code: String, post_no: u64 }`:
  - Matches direct FoolFuuka post URLs on enabled `ExternalArchiveProvider` hosts (e.g. `https://desuarchive.org/g/post/77702/`), resolving `post_no -> thread_no` via local `post_index` and FoolFuuka `/_/api/chan/post/` before opening `ChanRoute::Thread`.
- `ParsedTarget::Board { board_code: String }`:
  - Matches `g`, `/g/`, `https://boards.4chan.org/g/`.

---

## 3. Core API Data Models (`model::api`)

### `Post`, `ArchiveSubpost`, & `Thread` Schema
Represents an Original Post (`resto == 0`), Reply (`resto > 0`), or FoolFuuka `ArchiveSubpost` (`subnum > 0`, encoded via `encode_archive_subpost_key(no, subnum)` below `VIRTUAL_STREAM_SENTINEL_START`, rendered as `#<no>,<subnum>` with an `Archive` badge, and filterable via `settings.show_archive_subposts`):
- **Identity & Meta:** `no: u64`, `subnum: u64` (`0` for native 4chan posts; `> 0` for `ArchiveSubpost`s), `resto: u64`, `time: u64` (Unix seconds), `now: Option<String>`, `sticky: Option<u8>`, `closed: Option<u8>`, `archived: Option<u8>`, `archived_on: Option<u64>`, `deleted: Option<u8>` (local flag preserved when remote post is deleted).
- **Author & Badges:** `name: String` (defaults to `"Anonymous"`), `trip: Option<String>`, `id: Option<String>` (poster UID), `capcode: Option<String>`, `country: Option<String>` (2-letter ISO), `country_name: Option<String>`, `since4pass: Option<u32>`.
- **Content:** `sub: Option<String>` (subject), `com: Option<String>` (raw 4chan HTML or normalized FoolFuuka `comment_processed` HTML; raw `<a href="/<board>/thread/<thread_no>#p<post_no>">` targets are extracted before tag stripping via `extract_html_quote_targets`).
- **Attachment & External Archive Media (`tim.is_some()`):**
  - `tim: Option<u64>` (server timestamp filename), `filename: Option<String>` (original stem), `ext: Option<String>` (e.g. `".jpg"`, `".png"`, `".gif"`, `".webm"`, `".mp4"`).
  - `fsize: Option<u64>` (bytes), `md5: Option<String>` (24-char base64), `w: Option<u32>`, `h: Option<u32>`, `tn_w: Option<u32>`, `tn_h: Option<u32>`.
  - `spoiler: Option<u8>`, `custom_spoiler: Option<u8>`, `filedeleted: Option<u8>`.
  - `archive_thumb_url: Option<String>`, `archive_media_url: Option<String>`, `archive_media_unavailable: bool` (degrades gracefully to `[File unavailable on archive]` when an archive lacks `files` coverage or DMCA-purges media).
- **`Thread` Archive Provenance:** `posts: Vec<Post>`, `external_archive_source: Option<String>` (provenance domain when recovered/merged from an `ExternalArchive`), and `external_archive_synced: bool` (prevents repeated warm-404 catch-up polls once synced).

### HTML Comment Sanitization & Tokenization
Raw 4chan `com` HTML must be converted into clean, display-ready lines and interactive tokens without panicking on arbitrary UTF-8:
1. Convert `<br>`, `<br/>`, `<br />`, `<p>` to `\n`.
2. Strip HTML tags while preserving inner text.
3. Decode HTML entities (`&gt;` -> `>`, `&lt;` -> `<`, `&quot;` -> `"`, `&#039;` / `&apos;` -> `'`, `&amp;` -> `&`, plus numeric `&#N;` and `&#xH;`).
4. **Line & Token Classification:**
   - **Same-Thread Quote:** `>>123456` -> `QuoteTarget::SameThread(123456)`
   - **Cross-Thread Quote:** `>>>/g/123456` -> `QuoteTarget::CrossThread { board: "g", post_no: 123456 }`
   - **Cross-Board Link:** `>>>/g/` -> `QuoteTarget::Board("g")`
   - **External URL:** `https://...` or `http://...` -> `QuoteTarget::Url(url)`
   - **Greentext:** Any line starting with `>` (that is not a valid `>>` quote reference) is styled as greentext across the entire line.

---

## 4. Local Filesystem Archive & Caching (`model::archive_store` & `model::api::client`)

### `ArchiveStore` Coordinator (`crates/bough-plugin-chan/src/model/archive_store.rs`)
All path construction, media validation, atomic writes, and SQLite synchronization are owned by `ArchiveStore::new(storage_dir)`. No GUI or CLI module constructs `{storage_dir}/{board}/{YYYY-MM}/{thread_no}/` paths manually.
- **Path & Lookup Methods:** `year_month_from_unix(ts)`, `thread_dir(board, op_time, thread_no)`, `index_dir(board, op_time)`, `catalog_path(board)`, `flag_path(country_code)`, `find_existing_thread_dir(board, thread_no)`, `get_existing_thread_media(board, thread_no, post)`, `resolve_post_media(board, thread_no, post, is_expanded)`.
- **Board-Index Thumbnail Promotion:** When `resolve_post_media` locates a valid fallback thumbnail in `{board}/{YYYY-MM}/index/thumbnails/{tim}s.jpg` (before the thread's own thumbnail has finished downloading), it automatically promotes/copies that thumbnail into `{board}/{YYYY-MM}/{thread_no}/thumbnails/{tim}s.jpg` if the thread directory exists on disk.
- **Persistence & Indexing:** `load_cached_thread`, `save_and_merge_thread` (atomic `.part` write + ghost post preservation + SQLite upsert), `mark_thread_dead_on_404` (`archived = Some(1)`), `sync_thread_archive_status`, `rescan_all_to_db`.

### `ChanClient` Conditional-GET, RateLimiter & `ExternalArchive` Fallback (`crates/bough-plugin-chan/src/model/api/client.rs`)
- `ChanClient` executes all JSON and media requests through a two-lane per-origin `RateLimiter` (`RequestPriority::Interactive` preempting `RequestPriority::Background`, with independent spacing buckets for `ChanSite` (`1,000 ms` default) and each `ExternalArchiveProvider` domain (`1,500 ms` default or `min_interval_ms_override`), separate media concurrency semaphores (`4` for `ChanSite`, `2` per `ExternalArchive`), and HTTP `429` `Retry-After` backoff) over an internal `TransportBackend` enum (`TransportBackend::Reqwest` in production, `TransportBackend::Fixture` in offline tests).
- **Warm-404 & Cold-404 Recovery:** When `ChanSite` returns `404` on a thread fetch, `ChanClient` queries enabled `ExternalArchiveProvider`s covering that board in priority order (`/_/api/chan/thread/?board=<b>&num=<t>`), preserving local `GhostPost`s via `merge_thread_posts` on warm-404 catch-up, resolving missing `files` URLs from secondary file-hosting archives, and setting `external_archive_synced = true` so dead threads stop polling.
- **3-Step `post_no -> thread_no` Resolution (`resolve_post_thread_no`):** Cross-thread quotes and deadlinks resolve `thread_no` via `(1)` raw `<a href="/<board>/thread/<thread_no>#p<post_no>">` anchor metadata -> `(2)` local SQLite `post_index (board, post_no)` -> `(3)` FoolFuuka `/_/api/chan/post/?board=<b>&num=<p>` (with zero speculative `ChanSite` probes on deadlinks).

### Directory Layout
Root archive directory defaults to `dirs::data_dir()/rschan/archives/` (configurable via settings or `-d` CLI flag):

```
{storage_dir}/
├── archive.db                                       # SQLite metadata index
├── flags/
│   └── {country_code_lower}.gif                     # Cached country flag icons
└── {board}/
    ├── catalog.json                                 # Cached board catalog
    └── {YYYY-MM}/                                   # Year-Month of OP creation timestamp (UTC)
        ├── index/
        │   ├── {page}.json                          # Cached board index page
        │   └── thumbnails/
        │       └── {tim}s.jpg                       # Index/catalog thumbnails
        └── {thread_no}/
            ├── thread.json                          # Complete archived thread JSON
            ├── thumbnails/
            │   └── {tim}s.jpg                       # Thread post thumbnails
            └── {tim}{ext}                           # Full-resolution downloaded media
```

### Offline-First & Conditional HTTP Rules
1. **Archive-First Loading:** When opening a thread or board, immediately load and display cached local JSON if present on disk.
2. **Conditional Refresh:** When fetching from remote, read the local file's modification time and send an `If-Modified-Since` HTTP header. If the server returns `304 Not Modified`, keep the local data without re-downloading.
3. **Deleted Post Preservation (Ghost Posts):** When merging a remote `thread.json` update into an existing local `thread.json`:
   - Any post present in the local archive that is missing from the remote response must be **retained** in its chronological position (`no` order) and marked with `deleted = Some(1)`.
4. **Media Validation (`is_real_media_file`) & Instance-Owned Path/Media Caching:**
   - Before treating a local media file or thumbnail as cached, verify it exists, has size `> 64` bytes, and does not begin with HTML error tags (`<!DOCTYPE`, `<html`, `<head`, `404 Not Found`).
   - Each `ArchiveStore` owns an instance-scoped `Arc<ArchiveCaches>` (`thread_dirs`, `missing_thread_dirs`, `valid_media`, `negative_media`) invalidated on atomic writes (`write_media_file` / `save_thread`), background media download ticks (`invalidate_negative_caches`), and archive rescans so `view()` frames remain 100% pure and never execute filesystem `read_dir` or `File::open` syscalls or spawn background downloads.
5. **On-Demand Original Media & Explicit Load/Refresh Warming:**
   - Thumbnails (`{tim}s.jpg`) are warmed explicitly in `Message::{ThreadLoaded, BoardLoaded, CatalogLoaded}` and `switch_to_tab_kind` via `ChanClient`'s instance-owned `Arc<DownloadTracker>` (`active_download_count`, `take_media_updated`) so the UI refreshes within 100ms as thumbnails arrive.
   - Full-size images/videos (`{tim}{ext}`) are downloaded **only** when the user explicitly expands the media inline, opens it externally, or runs `rschan download`.

---

## 5. SQLite Archive Database (`model::db`)

Located at `{storage_dir}/archive.db` with `PRAGMA journal_mode = WAL`, `PRAGMA synchronous = NORMAL`.

### Schema
```sql
CREATE TABLE IF NOT EXISTS threads (
    board TEXT NOT NULL,
    thread_no INTEGER NOT NULL,
    op_time INTEGER NOT NULL,
    last_modified INTEGER NOT NULL,
    subject TEXT,
    comment TEXT,
    author TEXT,
    tripcode TEXT,
    replies_count INTEGER NOT NULL,
    images_count INTEGER NOT NULL,
    is_closed INTEGER NOT NULL DEFAULT 0,
    is_sticky INTEGER NOT NULL DEFAULT 0,
    is_dead INTEGER NOT NULL DEFAULT 0,
    op_media_tim INTEGER,
    op_media_filename TEXT,
    op_media_ext TEXT,
    op_media_w INTEGER,
    op_media_h INTEGER,
    op_media_size INTEGER,
    op_media_md5 TEXT,
    folder_path TEXT NOT NULL,
    has_thumbnail INTEGER NOT NULL DEFAULT 0,
    has_original_media INTEGER NOT NULL DEFAULT 0,
    is_fully_archived INTEGER NOT NULL DEFAULT 0,
    scanned_at INTEGER NOT NULL,
    PRIMARY KEY (board, thread_no)
);

CREATE INDEX IF NOT EXISTS idx_threads_board ON threads(board);
CREATE INDEX IF NOT EXISTS idx_threads_op_time ON threads(op_time);
CREATE INDEX IF NOT EXISTS idx_threads_last_modified ON threads(last_modified);
CREATE INDEX IF NOT EXISTS idx_threads_board_op_time ON threads(board, op_time DESC);

CREATE TABLE IF NOT EXISTS user_posts (
    board TEXT NOT NULL,
    thread_no INTEGER NOT NULL,
    post_no INTEGER NOT NULL,
    password TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    PRIMARY KEY (board, post_no)
);
CREATE INDEX IF NOT EXISTS idx_user_posts_thread ON user_posts(board, thread_no);

CREATE TABLE IF NOT EXISTS post_index (
    board TEXT NOT NULL,
    post_no INTEGER NOT NULL,
    thread_no INTEGER NOT NULL,
    PRIMARY KEY (board, post_no)
);
CREATE INDEX IF NOT EXISTS idx_post_index_thread ON post_index(board, thread_no);
```

### `is_fully_archived` Detection
A thread is marked `is_fully_archived = true` if and only if `thread.json` exists and **every** post in the thread that has an attachment (`tim.is_some()`) has a valid, non-corrupt original media file (`{tim}{ext}`) present on disk in the thread's folder.

---

## 6. Multi-Window Workspace & Hierarchical Tab Tree (`bough_core::workspace`, `bough_core::tab` & `model::tab`)

### Data Structures
- `TabId`: `u64` (monotonically increasing workspace-wide unique ID).
- `ShellTabKind<R>` (aliased in `rschan` as `TabKind = ShellTabKind<ChanRoute>`):
  - `Container`: Folder tab; in `rschan`, merges all descendant `Thread` tabs into a single chronological stream (`ContainerMergedView`), while `bough-iced` provides a 3-mode switcher (`PluginMerged`, `UnifiedFeed`, `FolderOverview`).
  - `Blank`: Empty new tab (`default_views::view_blank_tab`).
  - `View(ChanRoute)`:
    - `ChanRoute::Board { board_code, page, site }`
    - `ChanRoute::Thread { board_code, thread_no, title, site }`
    - `ChanRoute::Catalog { board_code, site }`
    - `ChanRoute::Archive { board_code: Option<String> }`
    - `ChanRoute::Custom { url, title }`
- `TabBadge`:
  - `primary_count: usize`, `highlight_count: usize`, `highlight_label: Option<String>`, `alert_label: Option<String>` (projected in `rschan` to `unread_count`, `unread_you_count` with `"You"`, and `"404"` when `is_dead`).
- `RouteHistory<R>`:
  - `back_stack: Vec<RouteHistoryEntry<R>>` and `forward_stack: Vec<RouteHistoryEntry<R>>` (bounded to `MAX_ROUTE_HISTORY = 50`), tracking in-place route transitions (`navigate_tab_in_place` / `replace_tab_in_place`, `go_back`, `go_forward`) independently per tab.
- `TabNode<R>`:
  - `id: TabId`, `parent_id: Option<TabId>`, `children: Vec<TabId>`
  - `title: String`, `kind: ShellTabKind<R>`, `is_collapsed: bool`, `is_private: bool`, `badge: TabBadge`, `route_history: RouteHistory<R>`
- `TabTree<R>` (Pure Single-Window Tree):
  - `nodes: HashMap<TabId, TabNode<R>>`, `root_tabs: Vec<TabId>`, `active_tab_id: Option<TabId>`, `is_private_window: bool`.
- `WindowWorkspace<W, R>` (Multi-Window Workspace Domain Container):
  - Owns `windows: HashMap<W, WorkspaceWindow<R>>` (`TabTree<R>` + `WindowGeometry`), `window_order: Vec<W>`, `focused_id: Option<W>`, `next_tab_id: TabId`, regular `closed_tabs` & `closed_windows`, and `#[serde(skip)]` `private_closed_tabs` & `private_closed_windows`, serializing cleanly as `WorkspaceSession<R>` in `tab_tree_session.json` and emitting `#[must_use] WorkspaceEffects<W, R>` on every mutation.

### Tree & Workspace Operations & Invariants
1. **Flattening (`flatten_visible`):** Depth-first traversal starting from `root_tabs`. If a node has `is_collapsed == true`, its descendants are omitted from the visible list, and `total_primary_count` aggregates the node's own `primary_count` plus all hidden descendants' counts.
2. **Adding Child Tabs:** Adding a child to a parent automatically sets `parent.is_collapsed = false` so the new child is immediately visible.
3. **Indentation (`increase_indent` / `decrease_indent`):**
   - `increase_indent(id)`: Makes `id` the last child of its immediately preceding sibling.
   - `decrease_indent(id)`: Promotes `id` to become the immediate next sibling of its current parent.
4. **Drag-and-Drop (`move_tab` & `WindowWorkspace::move_subtree`):**
   - Supports `DropPosition::Before(target_id)`, `DropPosition::After(target_id)`, and `DropPosition::Into(target_id)`.
   - **Cycle Prevention:** Moving a node into itself or any of its own descendants is a no-op.
   - Moving a parent tab moves its entire descendant subtree intact (and moving into a Private Window marks the subtree `is_private = true`).
5. **Recursive Removal, Subtree Splicing & Closed History (`close_tab`, `tear_off_subtree`, `reopen_closed_tab`, `reopen_closed_window`):**
   - Closing a tab via `WindowWorkspace::close_tab` extracts its `TabSubtree`, detaches it from its parent (or `root_tabs`), selects the nearest visible neighbor, records a `ClosedTabEntry` (capped at `MAX_CLOSED_TABS = 100`, skipping childless `Blank` tabs), auto-closes secondary windows when emptied, or spawns a fresh `Blank` tab when the last open window empties.
   - `navigate_in_window` (single-window `FocusOrOpen`) and `navigate_workspace` (all-regular-window CLI/IPC `FocusOrOpen`) replace childless `Blank` tabs (`active_tab_id` or `parent_id`) in-place rather than spawning children under empty tabs.
   - Closing a non-empty browser window records a `ClosedWindowEntry` (`WindowTreeSnapshot`, capped at `MAX_CLOSED_WINDOWS = 100`).
6. **Live Typed Plugin Topology (`PluginTopology::descendant_routes`):**
   - Returns all descendant `ChanRoute::Thread` routes in depth-first order directly from `ShellWorkspace` via `PluginRoute`'s cached `OnceLock<Arc<dyn Any + Send + Sync>>` for `Container` merged views.

---

## 7. Profile Persistence, Single-Instance IPC & Test Isolation

- **`ShellProfile` Directory Layout (`bough_runtime::profile`, `bough` vs standalone `rschan`):**
  - Shell settings: `<config_dir>/<profile>/shell.json` (`ShellSettings`: `ui_scale` [`0.5x–2.5x`, default `1.0x`], `ui_font_size` [`9pt–24pt`, default `13pt`], `tab_font_size` [`9pt–22pt`, default `12pt`], global `ThemePreset`, `PluginThemeOverride`s, `keep_sidebar_global_theme`, `image_scaling_mode`, `smooth_wheel_scrolling` & `smooth_keyboard_scrolling` / `ScrollPrefs` [both `false` by default], `shell_keybinds`, `stream_keybinds`, `plugin_keybinds`, `plugin_order`, `disabled_plugins`, `sidebar_width`, `fallback_browser_command`, `default_user_agent`, `use_account_cookies_in_private_tabs`, plus optional `custom_config_dir`, `custom_data_dir`, and `custom_session_file`). When `custom_config_dir` relocates `<config_dir>`, `SettingsController` dual-writes a bootstrap `shell.json` in `default_config_dir` so cold restarts discover custom profile directories automatically.
  - Per-plugin settings: `<config_dir>/<profile>/plugins/<plugin_id>.json` (e.g., `plugins/chan.json`, `plugins/notes.json`), rebound live via `PluginEvent::ProfilePathsChanged` when `Config Directory` or `Data Directory` changes.
  - Tab session snapshot: `<data_dir>/<profile>/tab_tree_session.json` (or `custom_session_file` when set; `WorkspaceSession<PluginRoute>` across open windows via `ShellWorkspace` in `bough-runtime` with `RuntimeWindowId`).
  - Per-plugin data root: `<data_dir>/<profile>/plugins/<plugin_id>/` (e.g., `plugins/chan/storage/archive.db` and `plugins/chan/cookies.json` with `0600` Unix permissions).
- **Toolkit-Namespaced Single-Instance Unix Socket IPC, `--no-ipc`, & Unclaimed URL Loop Guard (`bough_runtime::ipc`):**
  - Each `ShellProfile` scopes its Unix domain socket by both `app_id` and `toolkit_id`: `<runtime_dir>/<app_id>/<app_id>-<toolkit_id>.sock` (e.g. `bough-iced.sock`, `rschan-iced.sock`). Different UI toolkits (e.g. `iced` and `egui`) can run side-by-side against the same profile directories without colliding, and passing `--no-ipc` on the command line disables both IPC forwarding and socket listener binding (`profile.ipc_enabled = false`) for concurrent benchmark runs of the same binary.
  - Subsequent GUI CLI invocations serialize an `ExternalOpenRequest` (`urls`, `new_window`, `private_tab`, `private_window`, `background`, `no_ipc`, `profile_dir`) over the socket to the running matching-toolkit instance, targeting the last-focused non-private window by default (or spawning/targeting a private window when `--private-window` / `-p` is set).
  - When a URL submitted via CLI/IPC is not claimed by any enabled plugin: if an explicit `fallback_browser_command` is configured, `BrowserShell` forwards the URL there; otherwise it opens an in-tab `bough://unclaimed` notice instead of calling `xdg-open`/`open` (preventing infinite OS default-browser recursion when `bough` is registered as the default handler).
- **Strict Test Isolation Rule:**
  - Tests construct `ShellProfile::sandboxed(app_id, app_name, is_standalone, temp_dir)` or `TestSandbox` (`tests/common/mod.rs`), isolating `shell.json`, `plugins/*.json`, `tab_tree_session.json`, `cookies.json`, `archive.db`, and `<app>-<toolkit>.sock` inside temporary directories and never touching real user directories or spawning external OS browser processes.

---

## 8. Command-Line Interface (`crates/bough` & `src/main.rs`)

- **GUI & Single-Instance Tab Open:**
  - `bough [flags] [url...]` / `rschan [flags] [url...]`: Opens `[url...]` in the running toolkit-matching profile instance over IPC if active, or cold-starts `BrowserShell` (`--toolkit <iced|egui>` selects the UI frontend on dual-feature builds; `-p` / `--private` / `--private-window` targets/boots a Private Window; `--private-tab` opens private tabs in a regular window; `--background` / `--bg` opens tabs without stealing focus; `-n` / `--new-window` opens a new window; `--no-ipc` bypasses single-instance IPC forwarding and binding; `--profile-dir <DIR>` overrides the profile root).
- **Headless Plugin Subcommands (`PluginCore::execute_cli` / `RuntimeRouter::run_headless`):**
  - Multi-plugin `bough` namespaces plugin subcommands by plugin ID (`bough chan <subcommand> ...`), while standalone `rschan` accepts them directly at the top level (`rschan <subcommand> ...`), working identically in zero-GUI `--no-default-features` builds:
  - `download <TARGET> [-c <FILE>] [-d <DIR>]`: Loads `plugins/chan/cookies.json`, fetches thread JSON, saves `thread.json`, downloads all thumbnails and original media concurrently (up to 4 workers), updates `archive.db` (`is_fully_archived = true`), and prints a summary.
  - `screenshot <TARGET> [--posts <IDS>] [--mode <all|images|gallery>] [--width <PX>] [--expand-images] [-o <PATH>] [-c <FILE>] [-d <DIR>]`: Loads `plugins/chan/cookies.json` and renders offscreen PNG screenshots using `bough-iced` (`tiny-skia`) when `iced` is active or `bough-egui` (`egui-wgpu` headless `wgpu` pass) when `--features egui` / `--toolkit egui` is active (returning a clear capability diagnostic and exiting `1` when compiled with `--no-default-features` or `glow`-only without `wgpu`).
  - `import-cookies [--from-browser [DIR]] [--file <FILE>] [--raw <INPUT>] [--domain <DOMAIN>] [<INPUT>]`: Imports Cloudflare clearance (`cf_clearance` + bound `User-Agent`) or account cookies from local Firefox/LibreWolf/Zen/Chrome/Brave/Chromium profiles, a browser SQLite / Netscape `cookies.txt` / `Cookie-Editor` JSON file, or a raw `Copy as cURL` / HTTP header string into `plugins/chan/cookies.json` (`0600` Unix permissions), strictly filtered to `ChanPlugin`'s declared domains.
  - `rescan [--rebuild] [-c <FILE>] [-d <DIR>]` / `rebuild-db`: Scans `{storage_dir}` for all archived `thread.json` files, verifies thumbnails and full media on disk, and batch-upserts records into `archive.db` within a single SQLite transaction.

---

## 9. Private Tabs & Private Windows

- **Private Tab (`TabNode::is_private = true`):**
  - Can be opened in any window (`Ctrl+Alt+t` / `ShellCommand::NewPrivateTab` or right-click context menu) and is prefixed with `🕶️` in the sidebar.
  - Child tabs spawned from a Private Tab inherit `is_private = true`.
  - Fetches pass `archive: None` (`Option<&ArchiveStore>`) to `ChanClient`, bypassing all disk writes (`index_page_{N}.json`, `catalog.json`, `thread.json`) and SQLite `archive.db` updates (`threads` and `user_posts`).
  - Thumbnails, expanded images, and GIFs write into `SharedPrivateBytes` owned by `bough_runtime::MediaStore` (wrapped by `bough_iced::MediaCache`) and `ChanClient` (`ephemeral://chan/...` virtual keys) so media renders in the UI with zero local disk writes and zero global statics.
- **Private Window (`TabTree::is_private_window = true`):**
  - Opened via `Ctrl+Alt+n` (`ShellCommand::NewPrivateWindow`), right-click context menu, tearing off a Private Tab, or CLI `--private` / `-p`.
  - Marks all tabs inside it as `is_private = true` and displays `rschan [Private]` in the window title and `🕶️ TABS [PRIVATE]` in the sidebar header.
- **Ephemeral Private History & Session Sanitization:**
  - Private closed tabs and windows are stored in `WindowWorkspace`'s in-memory `private_closed_tabs` and `private_closed_windows` stacks (`#[serde(skip)]`) and never written to `tab_tree_session.json`.
  - When the **last** open Private Window or Private Tab is closed (`fx.all_private_closed`), `private_closed_tabs`, `private_closed_windows`, stashed private `PluginTabStore` entries, `SharedCookieStore::clear_private_overlay()` across all registered plugins (purging ephemeral `PrivateTab` `Set-Cookie` renewals, banner-imported cookies, and private `User-Agent` bindings), `MediaStore::clear_private()` (bumping `MediaCacheEpoch` to invalidate any in-flight worker decodes and GPU texture handles), and `PluginView::on_all_private_closed()` presentation caches (`ChanViewCaches`) are immediately purged.
