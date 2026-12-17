# 14 — Plugin Specification: `hn` (`HnPlugin`)

## 1. Identity & Claimed Routes

- **Plugin ID:** `"hn"` (`HnPlugin`, `HnCore`).
- **Default Short Protocol:** `hn:` expands to `https://news.ycombinator.com/`.
- **Claimed URLs (`HnRoute`):**
  - Ranked feeds (`HnFeedKind`): `https://news.ycombinator.com/`, `/news`, `/newest`, `/best`, `/ask`, `/show`, `/jobs`, and `hn:top`, `hn:new`, `hn:best`, `hn:ask`, `hn:show`, `hn:jobs`.
  - Discussion thread: `https://news.ycombinator.com/item?id=<uint64>`, `https://news.ycombinator.com/<uint64>`, or `hn:<uint64>`.
  - User profile: `https://news.ycombinator.com/user?id=<handle>`, `https://news.ycombinator.com/user/<handle>`, or `hn:user/<handle>`.
  - Full-text search: `https://hn.algolia.com/?q=<query>[&sort=byDate]`, `https://news.ycombinator.com/search/<query>`, or `hn:search/<query>`.

## 2. Hybrid Read-Only Protocol

`HnPlugin` is read-only in v1 (zero authentication required) and paces all outbound HTTP requests through `EndpointRateLimiter`:

- **Firebase `v0` (`https://hacker-news.firebaseio.com/v0/`):**
  - Ranked feed ID lists: `topstories.json`, `newstories.json`, `beststories.json`, `askstories.json`, `showstories.json`, `jobstories.json`.
  - Feeds hydrate 30 `HnStory` items per page via `item/{id}.json` with bounded concurrency; `Load More` appends the next 30 items.
  - User profiles: `user/{handle}.json` plus first 30 `submitted` items with `Load More` pagination.
- **Algolia HN API (`https://hn.algolia.com/api/v1/`):**
  - Discussion threads: primary `GET /items/{id}` hydrates the complete nested `HnCommentTree` in 1 HTTP request. If Algolia returns 404 or fails (e.g. brand-new unindexed item), `HnPlugin` **MUST** automatically fall back to recursive Firebase `item/{id}.json` hydration (bounded by safe depth and node caps).
  - Search: `GET /search?query=...&tags=story&page=<N>&hitsPerPage=30` (`Relevance`) or `GET /search_by_date?...` (`Date`).

## 3. Views, Navigation & Link Routing

- **Listings (`Feed`, `User`, `Search`):**
  - Default layout is vertical `VirtualStream` (`Stream`); pressing `V` or clicking the toolbar toggle switches to the shared virtualized `CatalogGrid` (`Catalog`) with an inline focusable `Load More` tile at the end when more stories are available.
  - Clicking a story card or pressing `Enter` / `o` opens the HN discussion thread in a child tab (`Alt+o`, middle-click, or modifier-click opens in background).
  - Clicking the domain pill, pressing `O` (`open_external_url`), or activating a `HintMode` badge on the external URL routes the external article URL through the browser shell first (opening in a claiming plugin if applicable, otherwise the system browser; secondary/Shift `HintMode` forces the system browser).
- **Discussion Threads (`HnCommentTree`):**
  - Default thread layout is **Flat** chronological (`Flat`); pressing `v` toggles **Threaded** indented rails (`Threaded`).
  - Toolbar sort cycles/selects `HN Order`, `Oldest`, or `Newest` (`s`).
  - Supports `c` / `C` / `J` / `K` / `h` / `l` / `H` / `L` / `CloseNested` / `JumpToNestedPost`: in `Flat` mode, `c` expands/collapses a comment's direct replies inline nested underneath (and on OP toggles all top-level replies), `C` toggles the root comment's inline reply branch, `l`/`h`/`H`/`J`/`K` navigate inline nested replies, and `L` expands the full local subtree; in `Threaded` mode, `c`/`C` collapse/expand comment subtrees. Also supports `^ parent` and `^^ root` in-thread jumps recorded in `StreamJumpList` (`Ctrl+o`/`Ctrl+i`), `HintMode` badges, `StreamSelection`, and chrome-free offscreen PNG `StreamScreenshot`s.
  - HN HTML comments (`<p>`, `<i>`, `<code>`, `<pre><code>`, `<a href>`, HTML entities, and `>`-prefixed quote lines) **MUST** parse into `RichTextSpan`s.
  - `[dead]`, `[flagged]`, and `[deleted]` comments are hidden by default (`hide_dead_comments = true`) and configurable in Settings.
- **In-Page Search (`/`):** Supports incremental `/` query matching across titles, authors/metadata, and bodies (`n`/`N` stepping, highlight toggle, and automatic match recomputation on pagination/sort/filter changes).

## 4. Persistence (`HnStore` in `hn_store.sqlite`) & Privacy

Two-tier SQLite WAL database (`hn_store.sqlite`) obeying global `RetentionPolicy` with per-plugin override:

```sql
CREATE TABLE IF NOT EXISTS scry_listings (
    cache_key TEXT PRIMARY KEY,
    payload_json TEXT NOT NULL,
    cached_at_unix INTEGER NOT NULL,
    last_accessed_unix INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS scry_documents (
    doc_key TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    author TEXT NOT NULL,
    url TEXT NOT NULL,
    item_count INTEGER NOT NULL DEFAULT 0,
    searchable_text TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    extra_meta_json TEXT NOT NULL DEFAULT '{}',
    archived INTEGER NOT NULL DEFAULT 0,
    cached_at_unix INTEGER NOT NULL,
    last_accessed_unix INTEGER NOT NULL
);
```

- `RollingCache` rows (`hn_listings` and `hn_threads WHERE archived = 0`) are subject to age/size pruning and `Clear Rolling Cache`.
- `ThreadArchive` rows (`hn_threads WHERE archived = 1`) are eviction-exempt and exposed in `ArchiveExplorer` (`scry://archive`) and `AgentBridge` (`fetch`, `search`, `list_archives`, `archive_thread`, `delete_archive_entry`).
- `PrivateTab`s **MUST NOT** read from or write to `hn_store.sqlite`.

## 5. Declarative Settings Sections

1. **Reading:** Default listing layout (`Stream` / `Catalog Grid`), default thread view mode (`Flat` / `Threaded`), default thread sort (`HN Order` / `Oldest` / `Newest`), hide `[dead]`/`[flagged]` comments (`true` default), max comment indent depth, auto-refresh interval (`Off` default), and shared Card & Catalog Layout override controls inheriting from main Appearance defaults.
2. **Filters:** Client-side substring and `/regex/i` filter rules matching title, domain, author, and comment body with `CollapseStub` (default) or `hide:` (`Hide`) actions.
3. **Archiving & Retention:** `RetentionPolicy` override, rolling cache stats, `Clear Rolling Cache`, and custom data directory.
4. **Appearance:** Links to per-plugin theme override controls.
