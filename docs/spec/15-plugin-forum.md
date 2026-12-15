# 15 — Plugin Specification: `forum` (`ForumPlugin`)

## 1. Identity, Site Registry & Claimed Routes

- **Plugin ID:** `"forum"` (`ForumPlugin`, `ForumCore`).
- **Default Short Protocol:** `forum:` expands to a forum site or arbitrary URL routed through `ForumPlugin` (with engine auto-detection for unregistered URLs).
- **Multi-Engine Architecture (`ForumEngine`):**
  - `ForumPlugin` uses a pluggable `ForumEngine` adapter boundary so multiple forum platforms can share one site registry, store, settings, and UI layer.
  - First engine: **`XenForo2Engine`** (XenForo 2.x HTML DOM protocol).
- **Configurable `ForumSite` Registry:**
  - Persisted in plugin settings with pre-seeded presets for **VI-Control** (`https://vi-control.net/community`), **XDA Forums** (`https://xdaforums.com`), and **IGN Boards** (`https://www.ignboards.com`), plus user-added custom sites (`site_id`, `name`, `base_url`, `engine`, `cookie_prefix`, optional custom route prefixes, `enabled`).
  - Host matching **MUST** normalize `www.` and apex hostnames (`example.com` ↔ `www.example.com`) while issuing outbound requests against the site's canonical `base_url`.
- **Claimed URLs (`ForumRoute`):**
  - `SiteIndex`: `<base_url>/` (categorized `ForumCategory` and `Subforum` directory).
  - `Subforum`: `<base_url>/forums/<slug>.<id>/[page-<N>]` or short route-filter alias `<base_url>/f/<slug>.<id>/[page-<N>]` (plus optional per-site custom prefixes).
  - `WhatsNew`: `<base_url>/whats-new/posts/[page-<N>]`.
  - `Thread`: `<base_url>/threads/<slug>.<id>/[page-<N>][#post-<M>]` or short alias `<base_url>/t/<slug>.<id>/[page-<N>][#post-<M>]`.
  - `Member`: `<base_url>/members/<slug>.<id>/` or short alias `<base_url>/m/<slug>.<id>/`.

## 2. Read-Only Protocol, Cookies & CDN/Auth Recovery

- `ForumPlugin` is read-only in v1 and paces all outbound HTTP requests through `EndpointRateLimiter` with capped response body reads.
- **`XenForo2Engine` Transport:**
  - Parses standard XenForo 2.x HTML DOM pages (`forum_list`, `forum_view`, `whats_new_posts`, `thread_view`, `member_view`) without requiring admin-only REST API keys.
  - Supports optional `SharedCookieStore` session and CDN clearance cookies per registered `ForumSite` domain (preserving all site session cookies alongside Cloudflare `cf_clearance` / `__cf_bm` / `_cfuvid`, Bunny Shield `bunny_shield` / `bunny_shield_chk`, and WAF/Fastly cookies), sends each domain's imported browser `User-Agent` per request with standard HTML navigation headers, and ingests response `Set-Cookie` headers (persisting only outside `PrivateTab`s).
  - Any `401` or `403` response (including Cloudflare `cf-mitigated: challenge`, Bunny Shield `cdn-challenge: true`, bare Fastly/WAF `403 Forbidden`, or guest-restricted member/search pages) **MUST** surface `AuthRecoveryBanner` prompting browser cookie import; `ForumPlugin` **MUST NOT** attempt to solve or bypass anti-bot challenges.

## 3. Views, Pagination, Quotes & Rich Content

- **`SiteIndex`:** Renders categorized `Subforum` cards in `VirtualStream` with thread/message counts and latest post metadata.
- **`Subforum` & `WhatsNew` Listings:**
  - Default layout is vertical `VirtualStream` (`Stream`); pressing `V` or clicking the toolbar toggle switches to the shared virtualized `CatalogGrid` (`Catalog`) with an inline keyboard-focusable `Load More` tile when additional pages exist.
  - Thread titles render in normal primary text color (`title_normal_weight: true` in `CatalogGrid`) to visually distinguish them from clickable accent links.
- **`Thread` View (Continuous Appendable Stream + Quote-Backlink Nesting):**
  - Opening a thread loads the requested page (page 1 by default, or `/page-N#post-M`) into a continuous appendable `VirtualStream`, with toolbar page controls (`Prev`, `Page X / Y`, `Next`) and an inline `Load Next Page` action.
  - **`PostReplyGraph` & Recursive Nesting:** `<blockquote data-quote="..." data-source="post:<id>">` blocks are parsed into `PostQuote` references linking each reply to its quoted `source_post_id`. Quoted posts display clickable `▸ N replies` / `▼ N replies` pills and support Scry's standard recursive `UniversalCard` inline nesting (`c`, `C`, `l`, `h`, `H`, `L`, `J`, `K`, `CloseNested`, `JumpToNestedPost`), with `L` bounded to `150` newly added local nodes.
  - **Rich Content & Media:** BBCode HTML parses into `RichTextSpan`s (bold, italic, underline, inline/block code, links, click-to-reveal spoilers, quote callouts). Embedded images and attachments render as clickable media pills wired to `MediaLightbox` (`Z` or click, RAM-only in `PrivateTab`). Third-party media embeds (YouTube, SoundCloud, Bandcamp, Vimeo) render as clickable callout pills.
  - **Card Widths:** Inherits global `Appearance` card layout via `PluginCardLayoutOverride` with `Tight` width default measured via `UniversalCardSpec` (including monospace code-block width protection).
- **Search, `HintMode`, Selection & Screenshots:**
  - Supports in-page `/` search, `OpenTabsSearch` (`Ctrl+Shift+f`), local SQLite archive search, `HintMode` (`;` / `Ctrl+Shift+u`), `StreamSelection`, chrome-free offscreen PNG `StreamScreenshot`s, and CLI `scry forum screenshot <url>`.

## 4. Persistence (`ForumStore` in `forum_store.sqlite`) & Privacy

Two-tier SQLite WAL database (`forum_store.sqlite`) obeying global `RetentionPolicy` with per-plugin override:

```sql
CREATE TABLE IF NOT EXISTS forum_listings (
    cache_key TEXT PRIMARY KEY,
    site_id TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    cached_at_unix INTEGER NOT NULL,
    last_accessed_unix INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS forum_threads (
    site_id TEXT NOT NULL,
    thread_id INTEGER NOT NULL,
    subforum_id INTEGER NOT NULL DEFAULT 0,
    title TEXT NOT NULL,
    author TEXT NOT NULL,
    url TEXT NOT NULL,
    loaded_pages INTEGER NOT NULL DEFAULT 1,
    total_pages INTEGER NOT NULL DEFAULT 1,
    post_count INTEGER NOT NULL DEFAULT 0,
    searchable_text TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0,
    cached_at_unix INTEGER NOT NULL,
    last_accessed_unix INTEGER NOT NULL,
    PRIMARY KEY (site_id, thread_id)
);
```

- Clicking **Archive** immediately persists all currently loaded thread pages into `ThreadArchive` (`archived = 1`) and automatically updates the archive as additional pages are loaded.
- An explicit **"Archive All Pages"** action fetches remaining pages sequentially through `EndpointRateLimiter` up to a configurable safety cap (`max_archive_all_pages`, default `50`) with live toolbar progress.
- `RollingCache` rows (`forum_listings` and `forum_threads WHERE archived = 0`) are subject to age/size pruning and `Clear Rolling Cache`.
- `ThreadArchive` rows (`forum_threads WHERE archived = 1`) are eviction-exempt and exposed in `ArchiveExplorer` (`scry://archive`) and `AgentBridge` (`fetch`, `search`, `list_archives`, `archive_thread`, `delete_archive_entry`).
- `PrivateTab`s **MUST NOT** read from or write to `forum_store.sqlite`.

## 5. Declarative Settings Sections

1. **Sites:** Inspect built-in `ForumSite` presets (VI-Control, XDA Forums, IGN Boards), toggle enabled state, add custom XenForo 2.x sites (`name`, `base_url`, optional `cookie_prefix`), and remove custom sites.
2. **Reading:** Default listing layout (`Stream` / `Catalog Grid`), max nested reply indent depth, `Archive All Pages` page cap (`50` default), auto-refresh interval (`Off` default), and shared Card & Catalog Layout override controls.
3. **Filters:** Client-side substring and `/regex/i` filter rules matching thread title, prefix, author, and post body with `CollapseStub` (default) or `hide:` (`Hide`) actions.
4. **Archiving & Retention:** `RetentionPolicy` override, rolling cache stats, `Clear Rolling Cache`, and custom data directory.
5. **Appearance:** Links to per-plugin theme override controls.
