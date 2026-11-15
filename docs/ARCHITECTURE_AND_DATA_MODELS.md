# Architecture & Data Models Specification

This document specifies the framework-agnostic domain model, unified `bough` plugin-shell architecture, network engine, local filesystem archive structure, SQLite schema, single-instance IPC, and CLI interface of `bough` and `rschan`. Everything in `crates/bough-core` and `crates/bough-plugin-chan/src/model` is pure Rust with **zero dependency on any GUI framework**.

---

## 1. Architectural Separation of Concerns (6-Crate Workspace)

To run both the multi-plugin `bough` browser shell and standalone single-plugin distributions like `rschan` on a single unified runtime with zero duplicated shell code, the workspace is organized into six crates (see [`docs/adr/0001-extract-bough-browser-shell.md`](adr/0001-extract-bough-browser-shell.md) and [`docs/adr/0002-unified-plugin-shell-and-standalone-profiles.md`](adr/0002-unified-plugin-shell-and-standalone-profiles.md)):

1. **Toolkit-Free Browser Shell Core (`crates/bough-core`):**
   - Zero GUI, HTTP, or SQLite dependencies (`serde` + `serde_json` only).
   - Owns `TabId`, `RouteMeta` (`&str` `display_type`/`icon_label` so arbitrary plugins never edit central icon tables), `ShellTabKind<R>` (`Blank`, `Container`, `View(R)`), `ContainerViewMode` (`Auto`, `PluginMerged`, `UnifiedFeed`, `FolderOverview`), `FeedItem` (cross-plugin chronological container feed item), `TabBadge` (with ancestor rollups across collapsed/container subtrees), per-tab `RouteHistory<R>` (`back_stack` / `forward_stack`, max 50 each), `NavAction<R>`, `TabNode<R>`, `FlatTabItem<R>`, `TabTree<R>`, `TabSubtree<R>`, `ClosedTabEntry<R>`, `ClosedWindowEntry<R>`, `WindowTreeSnapshot<R>`, private tab/window sanitization, 19-token `CustomColors` (`CustomColors::GROUPS` + hex validation/normalization helpers), `ThemePreset` (`Dark`, `Light`, `Yotsuba`, `YotsubaB`, `Tomorrow`, `Photon`, `CatppuccinMocha`, `LightsOut`, `Custom`), `PluginThemeOverride` (including per-plugin `Custom` palettes), `ShellSettings` (including `settings_window_width` & `settings_window_height`, editable `custom_config_dir` / `custom_data_dir` / `custom_session_file`, and `for_portable_export`), portable `SettingsBundle` (`version: 1`, `shell: ShellSettings`, `plugins: HashMap<String, serde_json::Value>`), `ExternalOpenRequest`, CLI arg parser (`parse_shell_cli_args`), and multi-key chord sequence types (`DomainKey`, `KeyPressInput`, `KeybindChord`, `KeybindSequence`, `KeybindAction`, `PluginKeybindSpec` with `category`, `ShellCommand`, `CompiledKeybinds<C>`, `CompiledSequenceMap<C>`, `parse_shell_chord_csv`, `parse_plugin_sequence_csv`).

2. **Unified Iced Browser Shell (`crates/bough-iced`):**
   - Re-exports `bough-core` and provides the single unified multi-window `BrowserShell` daemon host, `ShellProfile` (`multi_plugin` vs `standalone` + `sandboxed` + `apply_shell_path_overrides` + `rfd::AsyncFileDialog`-powered `pick_save_file` / `pick_open_file` / `pick_directory`), `PluginContext` (isolated per-plugin `plugins/<id>.json` and `plugins/<id>/`), `ViewPlugin` (sole public plugin trait with typed `Route`, `Settings`, and `Message`, responsive `view_settings_section(..., viewport_size)`, `on_close_overlay`, `on_profile_paths_changed`, `PluginOutcome::settings_status`, and portable `export_settings`/`apply_settings` hooks), `ViewRouter` (ordered URL routing priority, runtime plugin enable/disable, non-destructive dormant plugin tabs, closed-tab plugin state stash/restore, `PluginMerged`/`UnifiedFeed`/`FolderOverview` container rendering, `rebind_profile`, `on_close_overlay`, `export_all_plugin_settings`/`import_all_plugin_settings`/`reset_all_plugin_settings`/`reset_plugin_settings`, and `bough://unclaimed` fallback guard), standalone singleton `SettingsWindow` (`Ctrl+,` / `⚙ Settings`) alongside deep-linkable `bough://settings` `SettingsTab` (`view_settings_tab` with `< 680px` top-bar collapse, scrollable plugin panes, toolbar per-plugin/global resets, and fixed-height bottom `SettingsStatus` footer), `AuxiliaryWindow` (for plugin-owned companion windows such as detached Quick Reply), `Sidebar`, `Toolbar`, `PageLayout`, `SearchBar`, `capture_focused_keyboard`, and per-`ShellProfile` single-instance Unix domain socket IPC (`ipc.rs`).

3. **Reference Starter Plugin (`crates/bough-plugin-notes`):**
   - Minimal self-contained `NotesPlugin` (`id() == "notes"`) demonstrating `NotesRoute`, `NotesSettings`, `note:<slug>` and `https://notes.local/<slug>` URL routing, `bough://settings/notes:general` settings contribution, scoped multi-key sequences (`g g`), cross-plugin URL clicks, and `FeedItem` projection.

4. **Imageboard Plugin (`crates/bough-plugin-chan`):**
   - Implements `ChanPlugin` (`id() == "chan"`, `impl ViewPlugin`) plus headless `execute_plugin_cli` (`download`, `screenshot`, `rescan`, `rebuild-db`):
   - **Core Model Layer (`crates/bough-plugin-chan/src/model/` & `cli.rs`):**
     - **API & Multi-Site Engine (`model::api`):** URL routing, unified conditional-GET pipeline (`fetch_cached_json`) over `TransportBackend` (`Reqwest` or `Fixture`), JSON deserialization, HTML sanitization, comment tokenization, and background media downloading.
     - **Canonical Local Archive Coordinator (`model::archive_store`):** Single owner (`ArchiveStore`) of `{storage_dir}/{board}/{YYYY-MM}/{thread_no}/`, atomic `.part` writes, magic-byte media validation (`is_real_media_file`), ghost-post merging, and SQLite indexing.
     - **Local Archive Database (`model::db`):** SQLite index (`archive.db`) for instant local search, filtering, and directory rescanning.
     - **Per-Tab Session Domain State (`model::session`):** Framework-independent `TabSession<C>` owning per-tab data, `ThreadViewMode`, `CatalogSort`, inline quote nesting (`nested_quotes`), media expansion (`expanded_media`), `JumpList`, and domain transitions.
     - **Imageboard Route & Tab Adapter (`model::tab`):** Defines `ChanRoute` (`Board`, `Thread`, `Catalog`, `Archive`, `Custom` implementing `RouteMeta`) and unread / `(You)` / `404` `TabBadge` projection.
     - **Cookie & Auth Store (`model::cookie_store`):** Stores `pass_id`, `pass_enabled`, `4chan_pass`, `cf_clearance`, `captcha_ticket`, and `Set-Cookie` headers (`0600` Unix permissions).
     - **Command & 4chan X Filter Engines (`model::command`, `model::filter`, `model::settings`):** `AppCommand`, 14-category 4chan X regex/exact post filters, and `AppSettings` (`plugins/chan.json`).
   - **GUI Layer (`crates/bough-plugin-chan/src/gui/`):** Renders `BoardView`, `CatalogView`, `ThreadView`, `ContainerMergedView`, `ArchiveView`, `QuickReplyPanel` (docked overlay or detached `AuxiliaryWindow`), `bough://settings/chan:*` sections, `FeedItem` projection for mixed containers, and headless `tiny-skia` PNG screenshots.

5. **Multi-Plugin Shell Binary (`crates/bough`):**
   - Thin binary (`default = ["chan", "notes"]` Cargo features) launching `BrowserShell` with `ShellProfile::multi_plugin("bough", "Bough")`, dispatching `bough <plugin_id> <subcommand>` headless CLI commands and forwarding `bough [flags] [url...]` to a running `bough` instance over IPC (or cold-starting `BrowserShell`).

6. **Standalone `rschan` Binary & Re-Export Crate (Root `Cargo.toml`, `src/main.rs`, `src/lib.rs`):**
   - Thin standalone launcher registering only `ChanPlugin` with `ShellProfile::standalone("rschan", "rschan")`, dispatching top-level `rschan <subcommand>` (`download`, `screenshot`, `rescan`, `rebuild-db`) directly to `ChanPlugin` and running the exact same `BrowserShell` + IPC runtime. Re-exports `bough_plugin_chan::{cli, gui, model}` for downstream and integration test ergonomics.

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

### URL & Shorthand Target Parser (`parse_target_url`)
Parses user input from the URL bar or CLI into a `ParsedTarget`:
- `ParsedTarget::Archive { board_code: Option<String> }`:
  - Matches `archive`, `/archive`, `archive/g`, `/g/archive`.
- `ParsedTarget::Catalog { board_code: String }`:
  - Matches `/g/catalog`, `g/catalog`, `https://boards.4chan.org/g/catalog`.
- `ParsedTarget::Thread { board_code: String, thread_no: u64 }`:
  - Matches `/g/110203754`, `g/110203754`, `/g/thread/110203754`, `https://boards.4chan.org/g/thread/110203754#p110203754`.
- `ParsedTarget::Board { board_code: String }`:
  - Matches `g`, `/g/`, `https://boards.4chan.org/g/`.

---

## 3. Core API Data Models (`model::api`)

### `Post` Schema
Represents an Original Post (`resto == 0`) or Reply (`resto > 0`):
- **Identity & Meta:** `no: u64`, `resto: u64`, `time: u64` (Unix seconds), `now: Option<String>`, `sticky: Option<u8>`, `closed: Option<u8>`, `archived: Option<u8>`, `archived_on: Option<u64>`, `deleted: Option<u8>` (local flag preserved when remote post is deleted).
- **Author & Badges:** `name: String` (defaults to `"Anonymous"`), `trip: Option<String>`, `id: Option<String>` (poster UID), `capcode: Option<String>`, `country: Option<String>` (2-letter ISO), `country_name: Option<String>`, `since4pass: Option<u32>`.
- **Content:** `sub: Option<String>` (subject), `com: Option<String>` (raw HTML comment).
- **Attachment (`tim.is_some()`):**
  - `tim: Option<u64>` (server timestamp filename), `filename: Option<String>` (original stem), `ext: Option<String>` (e.g. `".jpg"`, `".png"`, `".gif"`, `".webm"`, `".mp4"`).
  - `fsize: Option<u64>` (bytes), `md5: Option<String>` (24-char base64), `w: Option<u32>`, `h: Option<u32>`, `tn_w: Option<u32>`, `tn_h: Option<u32>`.
  - `spoiler: Option<u8>`, `custom_spoiler: Option<u8>`, `filedeleted: Option<u8>`.
- **OP Statistics:** `replies: Option<u32>`, `images: Option<u32>`, `omitted_posts: Option<u32>`, `omitted_images: Option<u32>`, `unique_ips: Option<u32>`, `bumplimit: Option<u8>`, `imagelimit: Option<u8>`, `semantic_url: Option<String>`.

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

### `ChanClient` Conditional-GET Pipeline & Transport Seam (`crates/bough-plugin-chan/src/model/api/client.rs`)
- `ChanClient` executes all JSON fetches (`get_boards`, `get_catalog`, `get_threads`, `get_index_page`, `get_thread`, `get_archive_list`) through a single generic conditional-GET pipeline (`fetch_cached_json`) over an internal `TransportBackend` enum (`TransportBackend::Reqwest` in production, `TransportBackend::Fixture(Arc<dyn Fn(&str, Option<SystemTime>) -> Result<TransportResponse, ApiError>>)` in deterministic offline tests).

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
4. **Media Validation (`is_real_media_file`) & In-Memory Path/Media Caching:**
   - Before treating a local media file or thumbnail as cached, verify it exists, has size `> 64` bytes, and does not begin with HTML error tags (`<!DOCTYPE`, `<html`, `<head`, `404 Not Found`).
   - `ArchiveStore` maintains thread-safe in-memory caches (`THREAD_DIR_CACHE`, `MISSING_THREAD_DIR_CACHE`, `VALID_MEDIA_CACHE`, `NEGATIVE_MEDIA_CACHE`) invalidated on atomic writes, background media download ticks (`mark_media_updated` / `invalidate_negative_media_caches`), and archive rescans so `view()` frames never execute filesystem `read_dir` or `File::open` syscalls.
5. **On-Demand Original Media:**
   - Thumbnails (`{tim}s.jpg`) are fetched automatically in the background and tracked via atomic counters (`ACTIVE_DOWNLOAD_COUNT`, `MEDIA_UPDATED`) so the UI refreshes within 100ms as thumbnails arrive.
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
```

### `is_fully_archived` Detection
A thread is marked `is_fully_archived = true` if and only if `thread.json` exists and **every** post in the thread that has an attachment (`tim.is_some()`) has a valid, non-corrupt original media file (`{tim}{ext}`) present on disk in the thread's folder.

---

## 6. Hierarchical Tab Tree (`bough_core::tab` & `model::tab`)

### Data Structures
- `TabId`: `u64` (monotonically increasing unique ID).
- `ShellTabKind<R>` (aliased in `rschan` as `TabKind = ShellTabKind<ChanRoute>`):
  - `Container`: Folder tab; in `rschan`, merges all descendant `Thread` tabs into a single chronological stream (`ContainerMergedView`), while `bough-iced` provides a default clickable child-tab list view (`default_views::view_container_tab`).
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
- `TabTree<R>`:
  - `nodes: HashMap<TabId, TabNode<R>>`, `root_tabs: Vec<TabId>`, `active_tab_id: Option<TabId>`, `next_id: TabId`, `closed_tabs`, `closed_windows`, `secondary_windows`, `is_private_window`, plus `#[serde(skip)]` `private_closed_tabs` and `private_closed_windows`.

### Tree Operations & Invariants
1. **Flattening (`flatten_visible`):** Depth-first traversal starting from `root_tabs`. If a node has `is_collapsed == true`, its descendants are omitted from the visible list, and `total_unread_count` aggregates the node's own `unread_count` plus all hidden descendants' unread counts.
2. **Adding Child Tabs:** Adding a child to a parent automatically sets `parent.is_collapsed = false` so the new child is immediately visible.
3. **Indentation (`increase_indent` / `decrease_indent`):**
   - `increase_indent(id)`: Makes `id` the last child of its immediately preceding sibling.
   - `decrease_indent(id)`: Promotes `id` to become the immediate next sibling of its current parent.
4. **Drag-and-Drop (`move_tab`):**
   - Supports `DropPosition::Before(target_id)`, `DropPosition::After(target_id)`, and `DropPosition::Into(target_id)`.
   - **Cycle Prevention:** Moving a node into itself or any of its own descendants is a no-op.
   - Moving a parent tab moves its entire descendant subtree intact.
5. **Recursive Removal, Subtree Splicing & Closed History (`extract_subtree`, `insert_subtree`, `remove_tab`):**
   - Removing a tab extracts its `TabSubtree` (root node + all recursive descendants), detaches it from its parent (or `root_tabs`), selects the nearest visible neighbor if the active tab was removed, and records a `ClosedTabEntry` (capped at `MAX_CLOSED_TABS = 100`, skipping childless `TabKind::Blank` tabs).
   - `extract_subtree` and `insert_subtree` allow any tab subtree to be moved losslessly across windows or torn off into a new window (`can_move_to_new_window`).
   - Navigating on a childless `TabKind::Blank` ("New Tab") replaces that tab's `kind` and `title` in-place (`open_or_replace_blank`) rather than spawning a child tab underneath an empty parent.
   - Closing a non-empty secondary window records a `ClosedWindowEntry` (`WindowTreeSnapshot`, capped at `MAX_CLOSED_WINDOWS = 100`).
6. **Recursive Child Thread Collection (`collect_child_threads`):**
   - Returns all descendant `TabKind::Thread` nodes in depth-first order for `TabKind::Container` merged views.

---

## 7. Profile Persistence, Single-Instance IPC & Test Isolation

- **`ShellProfile` Directory Layout (`bough` vs standalone `rschan`):**
  - Shell settings: `<config_dir>/<profile>/shell.json` (`ShellSettings`: global `ThemePreset`, `PluginThemeOverride`s, `keep_sidebar_global_theme`, `shell_keybinds`, `plugin_priority`, `disabled_plugins`, `sidebar_width`, `fallback_browser_command`, plus optional `custom_config_dir`, `custom_data_dir`, and `custom_session_file`). When `custom_config_dir` relocates `<config_dir>`, `BrowserShell` dual-writes a bootstrap `shell.json` in `default_config_dir` so cold restarts discover custom profile directories automatically.
  - Per-plugin settings: `<config_dir>/<profile>/plugins/<plugin_id>.json` (e.g., `plugins/chan.json`, `plugins/notes.json`), rebound live via `ViewPlugin::on_profile_paths_changed` when `Config Directory` or `Data Directory` changes.
  - Tab session snapshot: `<data_dir>/<profile>/tab_tree_session.json` (or `custom_session_file` when set; `WindowTreeSnapshot<RouterRoute>` across primary + secondary windows).
  - Per-plugin data root: `<data_dir>/<profile>/plugins/<plugin_id>/` (e.g., `plugins/chan/storage/archive.db` and `plugins/chan/cookies.json` with `0600` Unix permissions).
- **Single-Instance Unix Socket IPC & Unclaimed URL Loop Guard (`bough_iced::ipc`):**
  - Each `ShellProfile` binds `<runtime_dir>/<profile>/ipc.sock`. Subsequent GUI CLI invocations serialize an `ExternalOpenRequest` (`urls`, `new_window`, `private`) over the socket to the running instance, targeting the last-focused non-private window by default (or spawning/targeting a private window when `--private` is set).
  - When a URL submitted via CLI/IPC is not claimed by any enabled plugin: if an explicit `fallback_browser_command` is configured, `BrowserShell` forwards the URL there; otherwise it opens an in-tab `bough://unclaimed` notice instead of calling `xdg-open`/`open` (preventing infinite OS default-browser recursion when `bough` is registered as the default handler).
- **Strict Test Isolation Rule:**
  - Tests construct `ShellProfile::sandboxed(name, temp_dir)` or `TestSandbox` (`tests/common/mod.rs`), isolating `shell.json`, `plugins/*.json`, `tab_tree_session.json`, `cookies.json`, `archive.db`, and `ipc.sock` inside temporary directories and never touching real user directories or spawning external OS browser processes.

---

## 8. Command-Line Interface (`crates/bough` & `src/main.rs`)

- **GUI & Single-Instance Tab Open:**
  - `bough [flags] [url...]` / `rschan [flags] [url...]`: Opens `[url...]` in the running profile instance over IPC if active, or cold-starts `BrowserShell` (`-p` / `--private` / `--private-window` targets/boots a Private Window; `-n` / `--new-window` opens a new window; `--profile-dir <DIR>` overrides the profile root).
- **Headless Plugin Subcommands:**
  - Multi-plugin `bough` namespaces plugin subcommands by plugin ID (`bough chan <subcommand> ...`), while standalone `rschan` accepts them directly at the top level (`rschan <subcommand> ...`):
  - `download <TARGET> [-c <FILE>] [-d <DIR>]`: Fetches thread JSON, saves `thread.json`, downloads all thumbnails and original media concurrently (up to 4 workers), updates `archive.db` (`is_fully_archived = true`), and prints a summary.
  - `screenshot <TARGET> [--posts <IDS>] [--mode <all|images|gallery>] [--width <PX>] [--expand-images] [-o <PATH>] [-c <FILE>] [-d <DIR>]`: Renders offscreen PNG screenshots using the headless `tiny-skia` `iced` renderer.
  - `rescan [--rebuild] [-c <FILE>] [-d <DIR>]` / `rebuild-db`: Scans `{storage_dir}` for all archived `thread.json` files, verifies thumbnails and full media on disk, and batch-upserts records into `archive.db` within a single SQLite transaction.

---

## 9. Private Tabs & Private Windows

- **Private Tab (`TabNode::is_private = true`):**
  - Can be opened in any window (`Ctrl+Alt+t` / `AppCommand::NewPrivateTab` or right-click context menu) and is prefixed with `🕶️` in the sidebar.
  - Child tabs spawned from a Private Tab inherit `is_private = true`.
  - Fetches pass `storage_dir: None` to `ChanClient`, bypassing all disk writes (`index_page_{N}.json`, `catalog.json`, `thread.json`) and SQLite `archive.db` updates (`threads` and `user_posts`).
  - Thumbnails, expanded images, and GIFs use `ArchiveStore`'s ephemeral in-memory store (`PRIVATE_MEDIA_ROOT = "__private_media__"`) so media renders in the UI with zero local disk writes.
- **Private Window (`TabTree::is_private_window = true`):**
  - Opened via `Ctrl+Alt+n` (`AppCommand::NewPrivateWindow`), right-click context menu, tearing off a Private Tab, or CLI `--private` / `-p`.
  - Marks all tabs inside it as `is_private = true` and displays `rschan [Private]` in the window title and `🕶️ TABS [PRIVATE]` in the sidebar header.
- **Ephemeral Private History & Session Sanitization:**
  - Private closed tabs and windows are stored in in-memory `private_closed_tabs` and `private_closed_windows` stacks (`#[serde(skip)]`) and never written to `tab_tree_session.json`.
  - When the **last** open Private Window is closed, `private_closed_tabs`, `private_closed_windows`, their `closed_tab_sessions`, and the in-memory private media cache are immediately purged.
