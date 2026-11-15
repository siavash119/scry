# Architecture & Data Models Specification

This document specifies the framework-agnostic domain model, network engine, local filesystem archive structure, SQLite schema, and CLI interface of `rschan`. Everything in the `model` layer is pure Rust (or pure business logic) with **zero dependency on any GUI framework**.

---

## 1. Architectural Separation of Concerns

To allow the Tree Style Tab browser shell to be reused in arbitrary non-imageboard applications and allow the GUI layer to be swapped or rebuilt in any framework, the workspace is divided into four strictly layered crates/modules (see [`docs/adr/0001-extract-bough-browser-shell.md`](adr/0001-extract-bough-browser-shell.md)):

1. **Toolkit-Free Browser Shell Core (`crates/bough-core`):**
   - Zero GUI, HTTP, or SQLite dependencies (`serde` + `serde_json` only).
   - Owns `TabId`, `RouteMeta`, `ShellTabKind<R>` (`Blank`, `Container`, `View(R)`), `TabBadge` (with ancestor rollups across collapsed/container subtrees), per-tab `RouteHistory<R>` (`back_stack` / `forward_stack`, max 50 each), `NavAction<R>`, `TabNode<R>`, `FlatTabItem<R>`, `TabTree<R>`, `TabSubtree<R>`, `ClosedTabEntry<R>`, `ClosedWindowEntry<R>`, `WindowTreeSnapshot<R>`, private tab/window sanitization, 19-token `CustomColors`, and toolkit-free keybind types (`DomainKey`, `KeyPressInput`, `KeybindChord`, `KeybindAction`, `ShellCommand`, `CompiledKeybinds<C>`).

2. **Reusable Iced Browser Shell (`crates/bough-iced`):**
   - Re-exports `bough-core` and implements `AppPalette` (`DARK_PALETTE`, `LIGHT_PALETTE`, `CustomColorsExt`), `Toolbar`, `PageLayout`, `SearchBar`, `Sidebar` (with inline `[◀][▶][URL input…][→]` and pluggable header quick-action buttons), `capture_focused_keyboard`, default `Blank`/`Container` views, `BrowserHost`, multi-window `BrowserShell<H>`, and heterogeneous `ViewPlugin` + `ViewRouter` composition (demonstrated in `crates/bough-iced/examples/multi_view.rs`).

3. **Imageboard Core Model Layer (`src/model/` & `src/cli.rs`):**
   - **API & Multi-Site Engine (`model::api`):** URL routing, unified conditional-GET pipeline (`fetch_cached_json`) over a local-substitutable `TransportBackend` seam (`Reqwest` or `Fixture`), JSON deserialization, HTML sanitization, comment tokenization, and background media downloading.
   - **Canonical Local Archive Coordinator (`model::archive_store`):** Single owner (`ArchiveStore`) of the `{storage_dir}/{board}/{YYYY-MM}/{thread_no}/` directory layout, atomic `.part` file writes, magic-byte media validation (`is_real_media_file`), ghost-post merging, and SQLite indexing.
   - **Local Archive Database (`model::db`):** SQLite index (`archive.db`) for instant local search, filtering, and directory rescanning.
   - **Per-Tab Session Domain State (`model::session`):** Framework-independent `TabSession<C>` owning per-tab data, view mode (`ThreadViewMode`), catalog sort (`CatalogSort`), inline quote nesting (`nested_quotes`), media expansion (`expanded_media`), Jump List (`JumpList`), and domain transitions (`navigate_next`, `navigate_prev`, `navigate_top`, `navigate_bottom`, `navigate_nested`, `toggle_root_post_nesting`, `toggle_sub_post_nesting`, `step_search_match`, `apply_loaded_thread`, `build_merged_posts`, `compute_container_unread_progress`, `reconcile_child_unread`, `toggle_quote_at_path`, `toggle_media_at_path`, `toggle_all_inline_media`, `apply_view_mode`, `apply_search_filter`, `jump_to_local_post`, `focused_post_with_context`, `focused_text_for_copy`, `update_unread_count`).
   - **Imageboard Route & Tab Tree Adapter (`model::tab`):** Defines `ChanRoute` (`Board`, `Thread`, `Catalog`, `Archive`, `Custom` implementing `bough_core::RouteMeta`), aliases `TabKind = ShellTabKind<ChanRoute>` and `TabTree = bough_core::TabTree<ChanRoute>`, and provides extension traits (`ChanTabKindExt`, `ChanTabNodeExt`, `ChanFlatTabItemExt`, `ChanTabTreeExt`) for unread / `(You)` / `404` `TabBadge` projection, route deduplication (`find_thread_tab`, `find_board_tab`, `find_catalog_tab`, `find_archive_tab`), `collect_child_threads`, and `RSCHAN_SESSION_PATH` persistence.
   - **Cookie & Auth Store (`model::cookie_store`):** Dedicated `dirs::data_local_dir()/rschan/cookies.json` (`0600` Unix permissions, auto-isolated in `std::env::temp_dir()` under `cargo test`) storing `pass_id`, `pass_enabled`, `4chan_pass`, `cf_clearance`, `captcha_ticket`, and `Set-Cookie` headers.
   - **Command & Keybinding Engine (`model::command`):** Semantic application commands (`AppCommand` implementing `bough_core::KeybindAction`, including `NavigateBack` / `NavigateForward`), chord parser (`bough_core::KeybindChord`), and user-configurable multi-chord mapping (`bough_core::CompiledKeybinds<AppCommand>`).
   - **4chan X Filter Engine (`model::filter`):** Regex and exact-string rule compiler and post matcher across 14 filter categories.
   - **Settings & Theme Data (`model::settings`):** JSON-serialized user preferences, path overrides, 19 hex color tokens (`bough_core::CustomColors`), and keybind chord conflict resolution (`AppSettings::update_action_keybinds`).

4. **Imageboard Presentation / GUI Layer (`src/gui/`):**
   - Composes `bough-iced` shell widgets (`Sidebar`, `Toolbar`, `PageLayout`, `SearchBar`, `AppPalette`, `capture_focused_keyboard`), instantiates `TabSession<iced::widget::text_editor::Content>`, dispatches asynchronous tasks, handles unified post-stream messages (`PostStreamMessage`) and settings messages (`SettingsMessage`), and renders imageboard views and offscreen PNG screenshots.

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

### `ArchiveStore` Coordinator (`src/model/archive_store.rs`)
All path construction, media validation, atomic writes, and SQLite synchronization are owned by `ArchiveStore::new(storage_dir)`. No GUI or CLI module constructs `{storage_dir}/{board}/{YYYY-MM}/{thread_no}/` paths manually.
- **Path & Lookup Methods:** `year_month_from_unix(ts)`, `thread_dir(board, op_time, thread_no)`, `index_dir(board, op_time)`, `catalog_path(board)`, `flag_path(country_code)`, `find_existing_thread_dir(board, thread_no)`, `get_existing_thread_media(board, thread_no, post)`, `resolve_post_media(board, thread_no, post, is_expanded)`.
- **Board-Index Thumbnail Promotion:** When `resolve_post_media` locates a valid fallback thumbnail in `{board}/{YYYY-MM}/index/thumbnails/{tim}s.jpg` (before the thread's own thumbnail has finished downloading), it automatically promotes/copies that thumbnail into `{board}/{YYYY-MM}/{thread_no}/thumbnails/{tim}s.jpg` if the thread directory exists on disk.
- **Persistence & Indexing:** `load_cached_thread`, `save_and_merge_thread` (atomic `.part` write + ghost post preservation + SQLite upsert), `mark_thread_dead_on_404` (`archived = Some(1)`), `sync_thread_archive_status`, `rescan_all_to_db`.

### `ChanClient` Conditional-GET Pipeline & Transport Seam (`src/model/api/client.rs`)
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

## 7. Persistence & Test Environment Isolation

- **Settings Path:** `dirs::preference_dir()/rschan/settings.json` (or `RSCHAN_CONFIG_PATH` environment variable).
- **Session Path:** `dirs::data_local_dir()/rschan/tab_tree_session.json` (or `RSCHAN_SESSION_PATH` environment variable).
- **Cookies Path:** `dirs::data_local_dir()/rschan/cookies.json` (or `RSCHAN_COOKIES_FILE` environment variable).
- **Strict Test Isolation Rule:**
  - Whenever running under `cargo test` (`cfg!(test)` or executable inside `target/debug/deps/`), `AppSettings::save()`, `TabTree::save_session()`, and `CookieStore::save()` **must never** write to the user's real home/config/local-data directories unless an explicit temporary path or env var override is provided by the test.

---

## 8. Command-Line Interface (`src/cli.rs`)

- `rschan` (no args): Launches the GUI application.
- `rschan -p` / `rschan --private` / `rschan --private-window`: Launches the GUI directly into a **Private Window** (`TabTree::is_private_window = true`) without loading or overwriting `tab_tree_session.json`.
- `rschan download <TARGET> [-c <FILE>] [-d <DIR>]`:
  - Parses `<TARGET>` (full URL or `board/thread_no` shorthand; rejects board/catalog targets with a descriptive error).
  - Fetches thread JSON, saves `thread.json`, downloads all thumbnails and all original media files concurrently (up to 4 parallel workers), updates `archive.db` with `is_fully_archived = true`, and prints a summary.
- `rschan rescan [--rebuild] [-c <FILE>] [-d <DIR>]` / `rschan rebuild-db`:
  - Scans `{storage_dir}` for all archived `thread.json` files, verifies thumbnails and full media on disk, and batch-upserts records into `archive.db` within a single SQLite transaction.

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
