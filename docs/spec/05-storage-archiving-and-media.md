# 05 — Storage, Two-Tier Archiving, Media Residency & Screenshots

## 1. On-Disk Profile Directory Layout

All paths are derived from `ShellProfile` (OS XDG/platform standard dirs by default, or `<DIR>/{config,data,cache,run}` under `--profile-dir <DIR>`):

```text
<config_dir>/
├── shell.json                                # ShellSettings (bootstrap read from default_config_dir/shell.json)
├── <app_id>-settings-backup.json             # Default SettingsBundle backup file
└── plugins/
    ├── <plugin_id>.json                      # Per-plugin settings JSON
    └── <plugin_id>/                          # Optional per-plugin auxiliary config files

<data_dir>/
├── tab_tree_session.json                     # WorkspaceSession (overridable via custom_session_file)
├── bookmarks.json                            # BookmarkStore
├── visit_history.json                        # VisitHistoryStore
├── screenshots/                              # Fallback/portable HardPath screenshots dir (standard OS profiles default to <Pictures>/<app_id>/)
├── saved_media/                              # Fallback/portable SavedMedia export dir (standard OS profiles default to <Downloads>/<app_id>/)
└── plugins/
    ├── chan/
    │   ├── cookies.json                      # SharedCookieStore (0600)
    │   └── storage/
    │       ├── archive.db                    # SQLite WAL (0600)
    │       └── {site}/{board}/{YYYY-MM}/{thread}/
    ├── x/
    │   ├── cookies.json                      # SharedCookieStore (0600)
    │   ├── graphql_ops_cache.json            # Discovered GraphQL query IDs
    │   ├── x_store.db                        # Pinned/archived SQLite WAL (0600)
    │   └── media/{thumbs,orig}/
    ├── reddit/
    │   ├── cookies.json                      # SharedCookieStore (0600)
    │   ├── reddit_store.sqlite               # SQLite WAL (0600)
    │   ├── media/
    │   └── threads/<id>/screenshots/
    ├── rss/
    │   ├── rss_store.sqlite                  # SQLite WAL (0600)
    │   ├── media/
    │   └── screenshots/
    └── notes/
        └── <sanitized_slug>.json             # NoteDocument JSON files

<cache_dir>/
├── rolling_cache/                            # Default RollingCache root (or rolling_cache_dir_override)
│   ├── chan/                                 # Chan rolling threads & media (never in archive.db)
│   ├── x/                                    # X rolling tier: x_store.db + media/{thumbs,orig}/
│   ├── reddit/                               # Reddit rolling media
│   └── rss/                                  # RSS rolling media
└── plugins/<plugin_id>/                      # Per-plugin scratch cache
```

---

## 2. Atomic Verified I/O & Unix Permissions (`0600` / `0700`)

### Atomic Write Contract (`write_atomic_0600`)
All sensitive or structured files (`cookies.json`, screenshots, downloaded media assets, SQLite backups) **MUST** be written atomically:
1. Create a sibling temp file `.{filename}.tmp.{pid}.{seq}` with Unix mode **`0600`** (owner read/write only).
2. Write all bytes and flush to disk (`fsync` / OS file flush).
3. Verify the written byte length matches the expected payload length (and, for media with known hashes/magic bytes, verify file signature/digest before committing).
4. Atomically rename the temp file over the destination path.

### Required Unix Permission Modes
- **`0600`:** All SQLite databases (`archive.db`, `x_store.db`, `reddit_store.sqlite`, `rss_store.sqlite`), `cookies.json`, persisted screenshots, downloaded media assets, copied browser cookie SQLite snapshots, and the Unix domain IPC socket.
- **`0700`:** Ephemeral `PrivateTab` external-player temp directory (`<XDG_RUNTIME_DIR | /dev/shm | temp_dir>/scry-ephemeral-media-<pid>/`) and temporary browser cookie snapshot working directories.

### Shared SQLite Bootstrap Pragmas
Every plugin SQLite database **MUST** execute these pragmas immediately upon open:
```sql
PRAGMA journal_mode=WAL;
PRAGMA synchronous=NORMAL;
PRAGMA foreign_keys=ON;
PRAGMA busy_timeout=5000;
```
Schema evolution uses idempotent `CREATE TABLE IF NOT EXISTS`, `CREATE INDEX IF NOT EXISTS`, and column-existence checks (`PRAGMA table_info(...)` + `ALTER TABLE ... ADD COLUMN`).

---

## 3. Two-Tier Storage & `RetentionPolicy`

Scry separates ephemeral browsing cache from permanent user archives:

| Tier | Location | Eviction | Indexed in `ArchiveExplorer`? |
|---|---|---|---|
| **`RollingCache`** | `<cache_dir>/rolling_cache/<plugin>/` | Automatically pruned by age (`rolling_max_age_days`, default `30`) and total size (`rolling_max_size_mib`, default `2048 MiB`) | **No** |
| **`ThreadArchive`** | `<data_dir>/plugins/<plugin>/...` | Never evicted automatically | **Yes** |
| **`FullMediaArchive`** | `<data_dir>/plugins/<plugin>/...` | Never evicted; fetches and persists all full-resolution media attachments | **Yes** |

### `RetentionPolicy` Modes
- `"RollingWithArchived"` (default): Browsed items go to `RollingCache`; explicitly archived items (`A` / `Alt+Shift+a`) are promoted to `ThreadArchive` / `FullMediaArchive`.
- `"ArchiveEverything"`: Every viewed thread/feed is automatically promoted to `ThreadArchive` (and `FullMediaArchive` if `archive_full_media_by_default == true`).
- `"ArchivedOnly"`: Nothing is written to `RollingCache`; only explicitly archived items are persisted.

### `ThreadArchiveState` Lifecycle
Each thread/feed tab reports one of:
- `Ephemeral`: Only in RAM (e.g., `PrivateTab` or `ArchivedOnly` unarchived).
- `RollingCached`: Stored in `RollingCache` (evictable).
- `ArchivedMetadata`: Promoted to `ThreadArchive` (metadata + thumbnails persisted).
- `ArchivedFullMedia`: Promoted to `FullMediaArchive` (all full-resolution attachments verified on disk).

### Rolling Cache Eviction & Pruning
- `AppRollingCacheStats` aggregates byte usage per plugin (`by_plugin: map<string, uint64>`) plus `other_bytes`.
- Eviction planning (`plan_rolling_evictions`) deletes oldest-accessed entries first (by `mtime` / `ingested_at_unix`) until both age (`<= rolling_max_age_days`) and total size (`<= rolling_max_size_mib`) budgets are satisfied.
- Pruning is throttled (`RollingPruneThrottle`) so rapid browsing never triggers continuous disk scans.

---

## 4. `SavedMedia` & `ArchiveExplorer` (`scry://archive`)

### `SavedMedia` (`S` / `Alt+Shift+s`)
- Quick-Save (`S`) copies or writes the focused media attachment into `<saved_media_dir>` (default `<Downloads>/<app_id>/` on standard OS profiles, falling back to `<data_dir>/saved_media/` when the OS reports no Downloads directory or when `custom_data_dir`, `--profile-dir`, or a test sandbox is active; overridable via `saved_media_dir_override`) with collision-safe filename deduplication (`name.ext`, `name (2).ext`). Existing files in `<data_dir>/saved_media/` are left untouched (no silent migration).
- Save As (`Alt+Shift+s`) opens a native OS file-save dialog.
- Open File Explorer (`Ctrl+e`) opens the active thread's archive or rolling cache folder in the OS file manager.

### `ArchiveExplorer` (`scry://archive`, `Ctrl+Shift+a`)
- Unified cross-plugin offline browser listing all permanently archived threads/feeds/notes (`ThreadArchive` and `FullMediaArchive`) across `chan`, `x`, `reddit`, `rss`, and `notes`.
- Uses virtualized scrolling (`VirtualStream`) with `FocusScrollAlignment` support (`j`/`k`/`g`/`G`/`PageUp`/`PageDown`/`t`/`b`) and renders OP/header thumbnails from local disk when available.
- Supports filtering by plugin ID, site (e.g. `4chan`), board/container (e.g. `/pol/`), text query (matching title, author, site, container, or ID), optional body search (`v` / `Search Bodies`), full-media-only filter, sorting (`Newest`, `Oldest`, `Most Replies`, `Title A–Z`), opening directly in a tab (even 100% offline), Markdown/JSON export, `Rescan` / `Rebuild DB` for plugins supporting disk rescan, or two-step delete.

---

## 5. `MediaStore` Byte-Budgeted In-Memory Residency

Decoded bitmaps and animated frames are managed by a central `MediaStore` with strict memory bounds:
- **Budgets:**
  - `warm_budget_bytes`: Default `256 MiB` (`media_warm_budget_mib` clamped `32..=2048 MiB`).
  - `thumbnail_budget_bytes`: Default `64 MiB`.
- **Residency Policies (`media_residency_policy`):**
  - `"warm_lru"` (default): Keeps recently decoded images warm in RAM up to `warm_budget_bytes` using LRU eviction.
  - `"evict_on_collapse"`: Releases decoded full-size bitmaps immediately when collapsed or scrolled out of pin scope.
- **Pin Scopes (`media_pin_scope`):**
  - `"viewport_visible"` (default): Only images currently intersecting the viewport (plus overscan) are pinned against LRU eviction.
  - `"active_tab_expanded"`: All expanded images in the active tab remain pinned.
- **Decode & GPU Tile Guardrails:**
  - `MAX_SYNC_RGBA_PIXELS = 512_000`: Images larger than 512k pixels **MUST** decode on a background worker thread, never on the UI thread.
  - `MAX_ATLAS_TILE_WIDTH = 2048`: Oversized tall/wide images are sliced into `<= 2048 px` tiles to respect GPU texture limits.
  - `STREAMING_GIF_RING_FRAMES = 4`: Animated GIFs stream frames through a bounded 4-frame ring buffer rather than decoding every frame into RAM upfront.
  - **Magic-Byte Format Sniffing & Persistence:** Disk decoders sniff image headers (`with_guessed_format`) rather than trusting filename extensions, and persisted/exported images normalize extensions from magic bytes (e.g., `.webp` for CDN `?auto=webp` responses).
  - **Inline MP4-to-GIF Transcoding:** Short silent looping MP4s (such as X `animated_gif` attachments, capped at `MAX_MP4_GIF_TRANSCODE_BYTES = 25 MiB`) transcode on demand to animated GIF bytes via `ffmpeg` (`pipe:0` first for zero-disk Private Tab isolation; `0600` auto-removed temp-file fallback only for non-private tabs), falling back to external player playback when `ffmpeg` is unavailable.
- **Private Cache Epoch:** `MediaCacheEpoch { global, key }` tags every private decoded asset; `AllPrivateClosed` atomically bumps the epoch and purges all private entries immediately.

---

## 6. Offscreen `StreamScreenshot` & `ScreenshotFilenameConfig`

Streams across `chan`, `x`, `reddit`, `rss`, `hn`, `forum`, and `UnifiedFeed` support deterministic offscreen PNG rendering (`P` focused/selected cards, `Ctrl+Shift+p` entire stream, `Alt+Shift+p` Save As, plus CLI `screenshot`):

- **Render Width & Content-Width Cropping:** `240..=4096 px`, default `960 px` (`screenshot_render_width` or `--width`). When card width mode is `Tight` or `Fixed` and no explicit render width override (`screenshot_render_width` or CLI `--width`) is set, the output PNG crops horizontally to the actual measured card content width (plus symmetric outer padding); when `Expand` is active or an explicit render width is specified, the output renders at the requested render width (centering `Fixed` cards horizontally within the canvas).
- **Fidelity:** Uses the exact same `UniversalCardSpec`, `CardMediaGrid`, theme tokens, global `post_font_size`, `timestamp_display_mode`, inline `Replies:` backlinks, community-note callouts, quote-post media strips, and `RichTextSpan` layout rules as the live stream view.
- **Output Targets:**
  - `screenshot_copy_to_clipboard` (default `true`): Copies rendered PNG to OS clipboard.
  - `screenshot_save_to_disk` (default `true`): Writes PNG via `write_atomic_0600` to either:
    - `"hard_path"` (default): `<screenshots_dir>` (`screenshots_directory_override` when set; otherwise `<Pictures>/<app_id>/` on standard OS profiles, falling back to `<data_dir>/screenshots/` when the OS reports no Pictures directory or when `custom_data_dir`, `--profile-dir`, or a test sandbox is active). Existing files in `<data_dir>/screenshots/` are left untouched (no silent migration).
    - `"relative_to_archive"`: Inside the thread/plugin archive directory (`.../screenshots/`).
- **Privacy Guard:** Screenshots taken from a `PrivateTab` **MUST NEVER** auto-write to disk (unless user explicitly invokes `Alt+Shift+p` Save As). In-flight private screenshot jobs carry `private_screenshot_epoch`; if `AllPrivateClosed` fires before completion, the job is discarded and the private clipboard is cleared.
- **Filename Template Tokens (`ScreenshotFilenameConfig`):**
  - UTC `strftime` tokens inside `{%...}` (e.g., `{%Y-%m-%d_%H-%M-%S}`).
  - Named tokens: `{plugin}`, `{site}`, `{collection}`, `{board}`, `{stream}`, `{thread}`, `{author}`, `{title}`, `{post}`, `{first}`, `{last}`, `{count}`, `{mode}`, `{target}`.
  - All interpolated values **MUST** be path-sanitized (strip path separators, NULs, control chars, `..`).

---

## 7. `ExternalMediaPlayer`, `yt-dlp`, & Proxy Propagation

- Pressing `O` (`open_external_media`) launches `external_player_command` (or OS default handler if empty) with the local file path or remote media URL.
- For streaming video URLs requiring extraction (e.g., X HLS/DASH, Reddit DASH audio+video), Scry invokes `yt_dlp_command` (default `"yt-dlp"`) in a background worker to mux/download into cache or an ephemeral `0700` temp directory (for `PrivateTab`s, deleted immediately on `AllPrivateClosed`).
- **Subprocess `ProxyPolicy` Propagation:**
  - `yt-dlp` invocations receive proxy configuration exclusively via child environment variables (`HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, and lowercase equivalents, plus `NO_PROXY`/`no_proxy` when non-empty) in `Manual` mode, clear those variables in `Direct` mode, and inherit the process environment unchanged in `System` mode — avoiding `--proxy` CLI arguments so proxy credentials never appear in process command lines.
  - External media player launches for remote URLs set `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` (and lowercase equivalents) to the configured proxy URL plus `NO_PROXY`/`no_proxy` (when non-empty) in `Manual` mode, clear those variables in `Direct` mode, and inherit the environment unchanged in `System` mode.
- **`PublicCookieless` SSRF & DNS-Leak Guard:** Arbitrary third-party media and archive fetches (`PublicCookieless`) skip local DNS resolution and IP pinning when `ProxyPolicy` is in `Manual` mode so target hostnames never leak via local DNS, while continuing to enforce `http`/`https` scheme checks and rejecting literal `localhost` / non-public IP hosts (unless loopback HTTP is explicitly allowed for local testing).
