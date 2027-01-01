# 09 — Plugin Specification: `chan` (4chan, 8chan.moe / LynxChan, & Umi Galaxy)

- **Plugin ID:** `"chan"`
- **Icon:** `"🍀"`
- **Standalone Profile:** `scry-chan`
- **Cookie Domain:** `4chan.org` (aliases: `4channel.org`, `4cdn.org`; bare fallback `"4chan_pass"`), plus per-site `8chan.moe` and `umigalaxy.com` (aliases: `media.umigalaxy.com`, `slop.umigalaxy.com`).

---

## 1. Supported Sites & URL Routing

`chan` supports three built-in site dialects via a unified `ChanSite` abstraction (each exposing `SiteCapabilities::supports_posting`):

| Site ID | Dialect | Posting | Canonical Web Origin | API Base | Media Base | Static / Sys Base |
|---|---|---|---|---|---|---|
| `"4chan"` | `FourChan` | Read + Write | `https://boards.4chan.org` | `https://a.4cdn.org` | `https://i.4cdn.org` | `https://s.4cdn.org` / `https://sys.4chan.org` |
| `"8chan.moe"` | `LynxChan` | Read + Write | `https://8chan.moe` | `https://8chan.moe` | `https://8chan.moe` | `https://8chan.moe` |
| `"umigalaxy.com"` | `UmiGalaxy` | Read-Only (`supports_posting = false`) | `https://umigalaxy.com` | `https://umigalaxy.com` | `https://media.umigalaxy.com` | `https://umigalaxy.com` |

### `BoardCode` Validation
- Valid board slugs MUST be `1..=32` lowercase ASCII characters from `[a-z0-9_-]`, MUST start and end with `[a-z0-9]`, and MUST NOT contain `".."`.
- Internal hyphens are permitted to support hyphenated boards such as `anime-manga`, while `+` remains reserved exclusively for composite `MultiBoard` syntax (`g+v+sci`).

### Route Types
- **Board Catalog:** `https://boards.4chan.org/{board}/[catalog]`, `4:{board}/`, `https://8chan.moe/{board}/[catalog.html]`, `8:{board}/`, `https://umigalaxy.com/explore/{board}/catalog`, `https://umigalaxy.com/explore/overboard/catalog`
- **Board Index Page:** `https://boards.4chan.org/{board}/{page}`, `https://umigalaxy.com/explore/{board}[?page={page}]`, `https://umigalaxy.com/explore/overboard[?page={page}]` (bare `https://umigalaxy.com/` and `https://umigalaxy.com/explore` route to Umi Galaxy's `overboard`; non-`/explore` paths such as `/clans`, `/profile`, `/media`, or `/lists` MUST remain unclaimed)
- **Thread:** `https://boards.4chan.org/{board}/thread/{thread_no}[#p{post_no}]`, `https://8chan.moe/{board}/res/{thread_no}.html[#q{post_no}]`, `https://umigalaxy.com/explore/{board}/{thread_no}[/{slug}][#p{post_no}]`
- **Merged Multi-Board Container:** When a `"Container"` tab contains multiple `chan` board/catalog tabs, `"PluginMerged"` displays a combined deduplicated catalog sorted by bump/reply/creation order.
- **Composite Multi-Board Routes (`/{b1}+{b2}+.../` & `/catalog`):** Disk-cache loads return any cached constituent boards immediately, and automatically trigger a background remote catchup across all constituent boards whenever any constituent board is uncached (`per_board.len() < boards.len()`) or stale (evaluated against the oldest constituent `min_mtime`, or missing mtime).

---

## 2. Wire Protocols

### 2.1 4chan Read-Only JSON & Media Endpoints
- Boards list: `GET {api_base}/boards.json`
- Catalog: `GET {api_base}/{board}/catalog.json`
- Threads index: `GET {api_base}/{board}/threads.json`
- Board index page: `GET {api_base}/{board}/{page}.json` (`page >= 1`)
- Thread JSON: `GET {api_base}/{board}/thread/{thread_no}.json` (supports `If-Modified-Since` using `http_validators` table; `304 Not Modified` preserves cached thread)
- Board archive list: `GET {api_base}/{board}/archive.json`
- Full media: `GET {image_base}/{board}/{tim}{ext}`
- Thumbnail: `GET {image_base}/{board}/{tim}s.jpg`
- Spoiler / Flags: `GET {static_base}/image/spoiler[-{cs}].png`, `GET {static_base}/image/country/[troll/]{code}.gif`

### 2.2 4chan Posting, T-Captcha, Deletion & Pass Auth
- **T-Captcha Challenge:** `GET {sys_base}/captcha?board={board}[&thread_id={thread_no}][&ticket={ticket}]`
  - Parses raw JSON or `.postMessage({"twister":{...}})` HTML wrapper.
  - Handles `"challenge": "noop"`, multi-choice image grid `tasks` (stripping hidden decoy spans with `display:none`/`opacity:0`/`width<3px`), legacy slider `img`/`bg` PNGs, and `pcd`/`cd`/`cd_until` cooldowns while preserving `ticket` (or clearing when `"ticket": false`).
  - Detects `mcl.spur.us` / Cloudflare interstitials and surfaces `AuthRecoveryState`.
- **Submit Thread / Reply:** `POST {sys_base}/{board}/post` (`multipart/form-data`, `Referer: https://boards.4chan.org/{board}/`, `Origin: https://boards.4chan.org`)
  - Fields: `MAX_FILE_SIZE=10485760`, `mode=regist`, optional `resto`, `name`, `email`, `sub`, `com`, `pwd`, optional `spoiler=on`, optional `t-challenge` + `t-response`, optional `upfile`.
  - Parses `<!-- thread:{t},no:{p} -->` on success (auto-recording `(You)` in `user_posts`) or `id="errmsg"` on failure.
- **Delete Post / File:** `POST {sys_base}/{board}/imgboard.php` (`application/x-www-form-urlencoded`): `mode=usrdel&{post_no}=delete&pwd={pwd}[&onlyimgdel=on]`.
- **4chan Pass Login:** `POST {sys_base}/auth` (`application/x-www-form-urlencoded`): `act=do_login&id={token}&pin={pin}&long_login=1`.
- **Email Verification Sign-In:** `{sys_base}/signin`.

### 2.3 8chan.moe / LynxChan Protocol
- Catalog: `GET https://8chan.moe/{board}/catalog.json`
- Thread: `GET https://8chan.moe/{board}/res/{thread_no}.json`
- Multi-file attachments: Each post may contain `files[]` with `path` (full media) and `thumb` (thumbnail), resolved against `https://8chan.moe`. Supports SHA-256 verification (`op_media_sha256`).
- Posting & CAPTCHA: LynxChan `captcha.js`, `newThread.js`, `replyThread.js`, `contentActions.js` (deletion) using session cookies and `bypassId`.

### 2.4 Umi Galaxy (`/lite` SSR HTML) Protocol (Read-Only)
- **Endpoints:**
  - Boards directory: `GET https://umigalaxy.com/explore`
  - Board index & overboard: `GET https://umigalaxy.com/explore/{board}[?page={page}]` (`page >= 1`; `overboard` carries per-thread `origin_board`)
  - Board catalog & overboard catalog: `GET https://umigalaxy.com/explore/{board}/catalog`
  - Thread: `GET https://umigalaxy.com/explore/{board}/{thread_no}` (supports `If-Modified-Since` → `304 Not Modified` via `http_validators`)
- **Streamed SSR & Soft-404 Semantics:**
  - Parsers MUST read document-level `.lp-post` nodes (including posts streamed inside hidden Suspense containers) and group board-index preview replies into `.lp-thread` shells using `.lp-pmbtn` metadata (`data-pm`, `data-t`, `data-b`).
  - `HTTP 200` soft-404 responses (`NEXT_HTTP_ERROR_FALLBACK;404` or `noindex` pages lacking thread/board content) MUST be treated as `404` / dead-thread responses.
  - Remote board archives do not exist on Umi Galaxy; archive lookups return empty and 4chan-only FoolFuuka external archive fallbacks MUST be skipped.
- **Media, Metadata & Markup Normalization:**
  - Attachments MUST preserve verbatim remote full and thumbnail URLs (`https://media.umigalaxy.com/{board}[/{16hex}]/{tim}.{ext}` and `...s.webp`) rather than reconstructing paths from `(board, tim, ext)`, ensuring moved threads retain working media URLs.
  - Catalog tile timestamps SHOULD be derived from the millisecond `{tim}` prefix in thumbnail URLs when present, falling back to bump-order fallback (`time = 0`) on text-only threads.
  - Comment HTML normalization MUST preserve `<s>...</s>` as strikethrough (`~~...~~`) and unwrap dead quotes (`<span class="lp-ql-dead">`) rather than converting `<s>` to 4chan spoilers, map `<span class="spoiler">` to `[spoiler]...[/spoiler]`, map `.lp-cap-admin`/`.lp-cap-mod` to `Post.capcode`, map `.lp-tag` clan/alliance tags to `Post.trip`, and parse cross-thread quote anchors `/explore/{board}/{thread_no}[/{slug}]#p{post_no}`.
- **Read-Only UI & Local Archiving Contract (`supports_posting = false`):**
  - Full local `ArchiveStore` (`RollingCache`, `ThreadArchive`, `FullMediaArchive` under `{storage_dir}/umigalaxy.com/{board}/{YYYY-MM}/{thread_no}/`), `CatalogGrid`, `MultiBoard` overboard, and `PostScreenshot` parity MUST be supported.
  - On any read-only `ChanSite` (`supports_posting = false`), toolbars and post cards MUST hide Quick Reply, New Thread, and Delete controls and disable click-to-quote on post numbers. Invoking any posting keybind (`OpenQuickReply`, `ToggleQuickReply`, `QuoteSelectedPost`, `DeleteSelectedPost`) on a read-only tab MUST NOT open a composer or deletion prompt and MUST emit a non-intrusive `TabToast` (`"{site_name} is read-only — posting is not supported"`).

### 2.5 External Archives (FoolFuuka 404 Catchup)
- Supports FoolFuuka REST JSON providers only (`import_4chan_x_archives_json` imports `"software": "foolfuuka"` and skips HTML-only `"fuuka"`).
- Default prioritized providers: `desuarchive` (`https://desuarchive.org`), `4plebs` (`https://archive.4plebs.org`), `b4k` (`https://arch.b4k.dev`), `thebarchive` (`https://thebarchive.com`), `palanq` (`https://archive.palanq.win`).
- Endpoints:
  - Thread catchup: `GET {base_url}/_/api/chan/thread/?board={board}&num={thread_no}`
  - Single-post cross-thread lookup: `GET {base_url}/_/api/chan/post/?board={board}&num={post_no}`
- On live `404`, if `!thread.external_archive_synced`, queries matching enabled providers for the board, normalizes `comment_processed` quote links (`/<board>/thread/<t>/#<p>`, `/<board>/post/<p>`, `#q<p>`) back to `>>p` / `>>>/board/p`, merges missing posts, and sets `external_archive_synced = true`.

---

## 3. SQLite Schema (`<storage_dir>/archive.db`)

Location: `<data_dir>/plugins/chan/storage/archive.db` (mode `0600`, WAL). Rolling cache threads in `<rolling_cache_root>/chan/` are **NEVER** indexed in `archive.db`.

```sql
CREATE TABLE IF NOT EXISTS threads (
    site TEXT NOT NULL DEFAULT '4chan',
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
    op_media_sha256 TEXT,
    folder_path TEXT NOT NULL,
    has_thumbnail INTEGER NOT NULL DEFAULT 0,
    has_original_media INTEGER NOT NULL DEFAULT 0,
    is_fully_archived INTEGER NOT NULL DEFAULT 0,
    scanned_at INTEGER NOT NULL,
    PRIMARY KEY (site, board, thread_no)
);
CREATE INDEX IF NOT EXISTS idx_threads_site_board ON threads(site, board);
CREATE INDEX IF NOT EXISTS idx_threads_op_time ON threads(op_time);
CREATE INDEX IF NOT EXISTS idx_threads_last_modified ON threads(last_modified);
CREATE INDEX IF NOT EXISTS idx_threads_site_board_op_time ON threads(site, board, op_time DESC);

CREATE TABLE IF NOT EXISTS user_posts (
    site TEXT NOT NULL DEFAULT '4chan',
    board TEXT NOT NULL,
    thread_no INTEGER NOT NULL,
    post_no INTEGER NOT NULL,
    password TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    PRIMARY KEY (site, board, post_no)
);
CREATE INDEX IF NOT EXISTS idx_user_posts_site_thread ON user_posts(site, board, thread_no);

CREATE TABLE IF NOT EXISTS post_index (
    site TEXT NOT NULL DEFAULT '4chan',
    board TEXT NOT NULL,
    post_no INTEGER NOT NULL,
    thread_no INTEGER NOT NULL,
    PRIMARY KEY (site, board, post_no)
);
CREATE INDEX IF NOT EXISTS idx_post_index_site_thread ON post_index(site, board, thread_no);

CREATE TABLE IF NOT EXISTS http_validators (
    site TEXT NOT NULL,
    url TEXT NOT NULL,
    last_modified TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (site, url)
);

CREATE TABLE IF NOT EXISTS extra_flags (
    site TEXT NOT NULL DEFAULT '4chan',
    board TEXT NOT NULL,
    post_no INTEGER NOT NULL,
    region TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (site, board, post_no)
);
```

### Thread Folder Layout
Default `ArchiveNamingConfig`: `{storage_dir}/{site}/{board}/{YYYY-MM}/{thread_no}/` containing `thread.json`, `thumbs/`, `media/`, and optional `screenshots/`.

---

## 4. Behavioral Features & CLI Subcommands

- **`(You)` & `(OP)` Quote Annotations:** Posts created via `QuickReply` or manually marked via `toggle_post_you` (`Alt+Shift+y`) are recorded in `user_posts`. Local quote links (`>>123456`) referencing the thread's OP render with a non-breaking (`U+00A0`) inline `(OP)` suffix (`>>123456 (OP)`), quotes referencing `(You)` posts render with a non-breaking `(You)` suffix (`>>123456 (You)`), and quotes to an OP that is also `(You)` render as `>>123456 (OP) (You)` so line wrapping never splits the suffix from the post number and tight card-width measurement accounts for the annotated text (with the full annotated token remaining a single clickable, hover-previewable quote link across all frontends, inline nested replies, `QuoteHoverPreview`, board previews, and `QuickReply` previews). Quotes to `(You)` posts highlight the replying post and increment the tab's `highlight_count` badge (triggering desktop notifications when configured).
- **Poster IDs, Capcodes, & Thread Unique Posters:** Boards with per-thread poster IDs (4chan `/pol/`, `/bant/`, 8chan.moe / LynxChan, and FoolFuuka archives) render deterministic colored `ID: <id> (<N>)` badges with always-visible per-thread post counts (using direct `#rrggbb` decoding for 6-hex 8chan.moe IDs, 4chan's hash for 4chan IDs, and distinct styling for staff IDs like `Heaven`/`Mod`/`Admin`/`Developer`/`Manager`/`Founder`) alongside `Post.capcode` (`## Mod`, `## Admin`, etc.) in both root and inline nested post headers. Clicking a `PosterId` badge (or pressing `I`) highlights all posts by that ID and displays a floating active-ID overlay chip (`ID: <id> (<N>) [▲][▼] [Only] [×]`) supporting wrapping prev/next navigation (`<`/`>`), filter-only narrowing (`Alt+Shift+i`), and `Escape` clearing. Thread toolbars also display `{N} IPs` when OP `unique_ips` (or 8chan.moe `uniquePosters`) is present, falling back to `{N} IDs` on ID-enabled boards when `unique_ips` is absent.
- **4chan X Filters:** Evaluates user filter rules (`stub;`, `op:only`, `boards:`) in real time on catalogs and threads.
- **Catalog & Gallery Grid Navigation (`catalog_navigation_mode`):** Inherits from global `CardLayoutSettings::catalog_navigation_mode` (or per-plugin `PluginCardLayoutOverride`) and can be toggled per tab via the shared `toggle_catalog_navigation_mode` (`Alt+Shift+g`) action between `"linear"` (default: `j` next item, `k` previous item) and `"vim_grid"` (2D grid navigation: `h` left, `j` down one row, `k` up one row, `l` right, with `[count]` support and clamping at row edges and ragged final rows) across both `Catalog` and `ThreadViewMode::Gallery` (Thread and Container Gallery views).
- **Soundposts (`[sound=<percent-encoded-url>]`):** Attachments whose original filename embeds one or more `[sound=...]` tags display a `🔊` corner overlay badge (appended to video badges as `▶ WEBM 🔊` / `▶ MP4 🔊`, or as a bottom-left `🔊` pill on image/GIF thumbnails) and a clickable `🔊` button beside the save-media download icon in the file-info row. Companion audio is fetched strictly on demand (never during automatic `FullMediaArchive` crawls), cookie-less, over HTTPS-only hosts matching `soundpost_trusted_hosts` (default: `files.catbox.moe`, `a.pomf.cat`, `zz.ht`, `0x0.st`, editable in Chan External Archives & Network settings) with loopback/private-IP SSRF blocking, per-hop redirect validation (max 3 hops), a `100 MiB` size cap, and audio magic-byte verification (`MP3`, `OGG/Opus`, `FLAC`, `WAV`, `M4A/MP4`, `WebM`). Verified audio is staged to an owner-only (`0600`) ephemeral temp file (purged with `PrivateTab` cleanup) and launched via `mpv --audio-file=<audio> --loop-file=inf` (plus `--image-display-duration=inf` for still images) when triggered via `o` or clicking `🔊`, while inline `e` expansion remains silent.
- **Extra Flags for 4chan (`ExtraFlag`):** Opt-in (disabled by default: `extra_flags_enabled = false`, `extra_flags_submit_enabled = false`) regional flag display and submission strictly scoped to 4chan `/int/`, `/sp/`, `/pol/`, and `/bant/`, completely disabled inside `PrivateTab`s (zero reads/writes), using cookie-less HTTPS-only requests against configurable `extra_flags_api_base` (default `https://api.flagtism.com`) and `extra_flags_assets_base` (default `https://raw.githubusercontent.com/flaghunters/Extra-Flags-for-4chan/master/flags/`). Batch lookups (`POST {api_base}/int/get_flags_api2.php`) run asynchronously with a 60-second one-retry window for newly posted unanswered posts, 15-second timeout, and exponential backoff (`5s` → `300s`). Resolved region chains persist in `archive.db` (`extra_flags`), verified `16×11` PNGs and `flag_list.txt` hierarchies cache under `<plugin_data_dir>/extra_flags_cache/` with `0600` atomic writes and path-traversal sanitization (missing/404 flags are omitted cleanly and negative-cached for the session), each level renders inline after the native country flag with hover tooltips (and in `PostScreenshot`s, skipped when a post lacks a native geo `country_name`), and Flag filter rules match ExtraFlag region names. When Submit is enabled and a Level 1+ region is configured via the cascading Settings picker, `QuickReply` offers a per-post checkbox and posts `regions[1..].join("||")` to `POST {api_base}/int/post_flag_api2.php` after 4chan accepts the post.
- **Native 4chan Board Flags (`board_flags`) & Inline Flag Names (`show_flag_names`):** On 4chan boards advertising `board_flags` (e.g., `/pol/`), `QuickReply` displays a dynamic `Flag` selector (with `"Geographic Location"` when `country_flags == 1` or `"None"` otherwise, sorted alphabetically by label), submits multipart `flag=<code>` on post, persists per-board selections in `board_selected_flags` (excluding `PrivateTab`s), and automatically disables `QuickReply`'s ExtraFlag checkbox (`"Geo flag required"`) whenever a non-geographic board flag is selected. Enabling `show_flag_names` (`false` default, in Chan Reading settings) prints each post's country/board flag name and resolved Extra Flag region names inline next to their flag icons in post headers and screenshots.
- **TeX Math Tags (`[math]` & `[eqn]`):** On boards with `math_tags == 1` in `boards.json` (with `"sci"` as fallback when board metadata is not yet cached), `[math]...[/math]` renders as `MathInline` and `[eqn]...[/eqn]` renders as `MathBlock` (with `boxed = true` when wrapped in `\boxed{...}`) via local LaTeX-to-Unicode formatting across thread posts, inline nested replies, merged containers, board index previews, catalog tiles, `QuickReply` preview, and offscreen screenshots. Tags inside `[code]...[/code]` and unclosed tags stay literal; `[spoiler]...[/spoiler]` hide/reveal is honored; in-page search (`/`) matches rendered math text; and post text copy (`y`) preserves raw LaTeX. Boards without `math_tags` leave `[math]`/`[eqn]` untouched.
- **Interleaved `BodyBlock` & Inline `LinkEmbed`s:** Across all `ChanSite`s (`4chan`, `8chan.moe`, `umigalaxy.com`, and custom sites), `PostCard` splits posts containing YouTube or X URLs into uncapped interleaved `BodyBlock::Text` and `BodyBlock::LinkEmbed` segments directly beneath each URL's line (while keeping a single selectable body buffer for posts without embeds). Respects `ShellSettings.link_embed_mode` (`"off"`, `"click_to_load"` default, `"auto_load"`), downgrades `"auto_load"` to `"click_to_load"` with strictly memory-only caching in `PrivateTab`s, registers 1 `HintMode` target (`chan:embed:<path>:<idx>`) per embed card, launches resolved YouTube embeds in `ExternalMediaPlayer` (preserving start timestamps) and X embeds via `CrossUrlRequest` into `XPlugin` (each with a secondary `"Open in Browser"` action), and renders only already-cached `Loaded` embeds in `PostScreenshot` (suppressing unloaded/loading/failed stubs).
- **CLI Subcommands (`scry chan ...` / `scry-chan ...`):** `import-cookies`, `download <URL>`, `screenshot <TARGET> [--posts ...] [--mode ...] [--width N]`, `rescan`, `rebuild-db`.
