# 10 — Plugin Specification: `x` (X / Twitter Personal-Session Client)

- **Plugin ID:** `"x"`
- **Icon:** `"𝕏"`
- **Standalone Profile:** `scry-x`
- **Cookie Domain:** `x.com` (alias: `twitter.com`; account cookies: `auth_token`, `ct0`; access cookies: `guest_id`, `gt`, `cf_clearance`).

---

## 1. Supported Routes

| Route | URL / Shorthand Patterns |
|---|---|
| **Home Timeline** | `https://x.com/home`, `x:home` (Following / For You toggle) |
| **Explore / Regional Trends** | `https://x.com/explore`, `x:explore`, `x:trends[/<location>]` |
| **Notifications** *(planned / not yet implemented)* | `https://x.com/notifications`, `x:notifications` |
| **Bookmarks** | `https://x.com/i/bookmarks`, `x:bookmarks` |
| **Search** | `https://x.com/search?q=<query>[&f=live\|top\|image\|video]` |
| **User Profile** | `https://x.com/<handle>[/with_replies\|/media]`, `x:<handle>` *(note: `/likes` is planned / not yet implemented)* |
| **Status / Conversation** | `https://x.com/<handle>/status/<status_id>`, `https://twitter.com/i/status/<status_id>` |
| **List** | `https://x.com/i/lists/<list_id>` |

---

## 2. Wire Protocols & Discovery

### 2.1 Authentication Headers
Authenticated requests to `https://x.com/i/api/...` include:
- `Authorization: Bearer <web_client_bearer_token>`
- `x-csrf-token: <ct0 cookie value>`
- `x-twitter-auth-type: OAuth2Session`
- `x-twitter-active-user: yes`
- `Cookie:` header from `SharedCookieStore` (respecting `PrivateTab` isolation).

### 2.2 Dynamic GraphQL Operation Registry (`graphql_ops_cache.json`)
X periodically rotates GraphQL `queryId` hashes. The client maintains a `GraphQlOpsRegistry`:
1. Persisted at `<data_dir>/plugins/x/graphql_ops_cache.json`.
2. Maps operation names (`HomeTimeline`, `HomeLatestTimeline`, `UserByScreenName`, `UserTweets`, `UserTweetsAndReplies`, `UserMedia`, `TweetDetail`, `SearchTimeline`, `Bookmarks`, `CreateTweet`, `DeleteTweet`, `FavoriteTweet`, `UnfavoriteTweet`, `CreateRetweet`, `DeleteRetweet`, `CreateBookmark`, `DeleteBookmark`, etc.) to `{ query_id, features, field_toggles }`.
3. On `HTTP 404` or GraphQL operation mismatch, automatically refreshes operation hashes from X's public web JS bundle and updates `graphql_ops_cache.json`.

### 2.3 Read-Only Fallbacks (Unauthenticated / Guest)
When no `auth_token` is present (or in a `PrivateTab` with `use_account_cookies_in_private_tabs == false`):
- Individual status URLs fall back to X's public Syndication API (`https://cdn.syndication.twimg.com/tweet-result?id=<id>&token=<token>`) or guest token activation (`POST https://api.x.com/1.1/guest/activate.json`) where available.
- If an endpoint strictly requires login (e.g., Home Timeline, Bookmarks, Search), surface `AuthRecoveryState` (`LoginRequired`) with one-click browser cookie import.

### 2.4 Regional Trends
- Fetches WOEID-mapped regional trends (e.g., `"United States"`, `"Worldwide"`, `"Japan"`, etc.) via Explore/Trends endpoints and exposes them both in GUI (`x:explore`) and CLI (`scry x trends "<region>"`).

### 2.5 Publishing (`XComposer`) & Circuit Breakers
- `XComposer` (`DockablePanel` key `"x_composer"`) supports new posts, replies (`in_reply_to_tweet_id`), quote-posts (`attachment_url`), and media uploads (chunked `INIT` / `APPEND` / `FINALIZE` / `STATUS` via `upload.x.com/i/media/upload.json`).
- **Write Circuit Breakers:** If an account-mutating endpoint returns `HTTP 401`, `HTTP 403` (locked/suspended/CSRF), or `HTTP 429`, the client trips a per-action cooldown circuit breaker and surfaces `AuthRecoveryState` rather than retrying writes blindly.

### 2.6 CDN Media Concurrency & Persistence
- Configures `media_concurrency_overrides["twimg"] = 16` on `EndpointRateLimiter` for multiplexed `pbs.twimg.com` fetches (still bounded and honoring `429`/`503` `Retry-After` backoff).
- Prioritizes the leading visible window (`VISIBLE_THUMB_PRIORITY_WINDOW = 12` attachments in stream order) at `RequestPriority::Interactive` and yields off-screen `Background` tail tasks once so on-screen posts claim wave-1 permits first.
- Offloads `XStore` SQLite/disk media persistence (`write_thumb_bytes` / `write_orig_bytes`) to a blocking I/O worker pool so disk writes never stall async network workers.

---

## 3. Two-Tier SQLite Schema (`x_store.db`)

X uses **two separate SQLite databases with identical DDL** (both mode `0600`, WAL):
- **Pinned / Archived Tier:** `<data_dir>/plugins/x/x_store.db` + `<data_dir>/plugins/x/media/{thumbs,orig}/`
- **Rolling Tier:** `<rolling_cache_root>/x/x_store.db` + `<rolling_cache_root>/x/media/{thumbs,orig}/`

```sql
CREATE TABLE IF NOT EXISTS posts (
    status_id INTEGER PRIMARY KEY,
    author_handle TEXT NOT NULL,
    created_at_unix INTEGER NOT NULL,
    ingested_at_unix INTEGER NOT NULL,
    pinned INTEGER NOT NULL DEFAULT 0,
    deleted INTEGER NOT NULL DEFAULT 0,
    post_json TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_posts_pinned_ingested
    ON posts(pinned, ingested_at_unix ASC);

CREATE TABLE IF NOT EXISTS threads (
    focal_status_id INTEGER PRIMARY KEY,
    ingested_at_unix INTEGER NOT NULL,
    pinned INTEGER NOT NULL DEFAULT 0,
    deleted INTEGER NOT NULL DEFAULT 0,
    thread_json TEXT NOT NULL,
    archive_rel_dir TEXT,
    full_media_archived INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_threads_pinned_ingested
    ON threads(pinned, ingested_at_unix ASC);

CREATE TABLE IF NOT EXISTS thread_posts (
    focal_status_id INTEGER NOT NULL,
    status_id INTEGER NOT NULL,
    PRIMARY KEY (focal_status_id, status_id)
);
CREATE INDEX IF NOT EXISTS idx_thread_posts_status
    ON thread_posts(status_id);

CREATE TABLE IF NOT EXISTS media_assets (
    media_id TEXT PRIMARY KEY,
    status_id INTEGER NOT NULL,
    thumb_rel_path TEXT,
    orig_rel_path TEXT,
    thumb_bytes INTEGER NOT NULL DEFAULT 0,
    orig_bytes INTEGER NOT NULL DEFAULT 0,
    updated_at_unix INTEGER NOT NULL,
    pinned INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_media_assets_status
    ON media_assets(status_id);
CREATE INDEX IF NOT EXISTS idx_media_assets_pinned_updated
    ON media_assets(pinned, updated_at_unix ASC);

CREATE TABLE IF NOT EXISTS feed_views (
    route_key TEXT PRIMARY KEY,
    updated_at_unix INTEGER NOT NULL,
    profile_json TEXT,
    page_json TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_feed_views_updated
    ON feed_views(updated_at_unix ASC);
```

---

## 4. Behavioral Features & CLI Subcommands

- **Conversation Display Modes:** Defaults to **Flat** (`FlatChronological`, chronological stream with Chan-style on-demand inline reply nesting); press `v` (`toggle_thread_mode`) or configure `default_conversation_mode` in Settings to switch to **Nested** (`ThreadedTree`).
- **Multi-Attachment Cards & `QuotePost` Media:** Supports up to 4 photos, animated GIFs (expanding inline via `ffmpeg` MP4-to-GIF transcoding when `ffmpeg` is on `PATH`, with external player fallback and direct MP4 playback via `Play` / `Shift+Enter`), native videos (highest-bitrate MP4 or HLS via `yt-dlp`), and embedded `QuotePost` cards with a compact read-only thumbnail strip (up to 4 items, play overlay on video/GIF, honoring `blur_sensitive_media`).
- **Community Notes (`CommunityNote`):** Parses X `birdwatch_pivot` payloads (including entity URL expansion and `TweetWithVisibilityResults` wrappers) into optional `XPost.community_note` (backward-compatible with existing `x_store.db` rows). Renders a compact bordered context callout below the post body with clickable links (static on `for_screenshot`) when `XSettings::show_community_notes` is `true` (default `true`, toggled under **Settings → Reading**).
- **View Quotes (`quoted_tweet_id:<status_id>`):** Compact ghost `IconId::QuoteRight` footer button (tooltip `"View Quotes"`, omitted on `for_screenshot`) and keybind `Alt+Shift+q` (`view_post_quotes`) open `XRoute::Search { query: "quoted_tweet_id:<status_id>", tab: Latest }` in a new child tab (preserving `PrivateTab` isolation).
- **Author `UserProfile` Navigation & `HintMode`:**
  - `@handle` labels across all 4 `XCard` surfaces — root `XPost` header, expanded inline nested reply `XCard` header, embedded `QuotePost` header, and `Repost` attribution (`Reposted by Name @handle`) — are interactive links (`text_secondary` idle → `accent` on hover; static plain text when `for_screenshot == true`). Primary click opens `XRoute::UserProfile` in a new child tab; middle-click or `Ctrl`/`Cmd`-click opens in a background child tab, preserving `PrivateTab` isolation.
  - **Keybinds:** `Alt+u` (`open_focused_author`) opens the focused post's author `UserProfile` in a new child tab; `Alt+Shift+u` (`open_focused_author_background`) opens it in a background child tab (follows the active nested reply sub-focus when focused on an inline nested reply).
  - **`HintMode` (`Ctrl+Shift+u` / `;`):** Emits inline hint badges for visible root authors (`x:author:{sid}`), reposters (`x:reposter:{sid}`), quoted authors (`x:qauthor:{sid}`), expanded nested reply authors (`x:nauthor:{path_key}`), and visible `Explore`/`Trends` cards (`x:card:{item_key}` → `trend:{query}`).
- **Live X Search Bar (`Search`, `Trends` & `UserProfile`):**
  - `XRoute::Search`, `XRoute::Trends`, and `XRoute::UserProfile` include a live server-side query input in the toolbar (`PluginInputRole::Custom("x_live_search")`, focused and selected via `Alt+/` `focus_x_search`).
  - Pressing `Enter` on `XRoute::Search` replaces the active tab's query (preserving `SearchTab` and pushing `RouteHistory`); pressing `Enter` on `XRoute::Trends` opens a new child `XRoute::Search { tab: Top }` tab; pressing `Enter` on `XRoute::UserProfile` (`"Search @handle…"`) opens a new child `XRoute::Search { query: "from:<handle> <draft>", tab: Top }` tab without double-prepending `from:` if already typed. Empty/whitespace queries are ignored.
- **Filter Rules (`XFilterRule`):** Hide or collapse-stub posts by handle, keyword/regex, repost/reply status, or media-only toggle (`i`).
  - **1-Click Local Author Filter:** `UserProfile` headers include a `Filter @handle` / `Filtered` toggle button, and `XCard` footers include a compact frameless ghost `IconId::EyeSlash` toggle button (tinted `accent_orange` when active; omitted when `for_screenshot == true`). Toggling adds or removes a reversible client-side `XFilterRule` (`XFilterKind::Handle`, `XFilterAction::CollapseStub`) persisted in `XSettings.filter_rules` with zero account-mutating writes.
- **CLI Subcommands (`scry x ...` / `scry-x ...`):** `import-cookies`, `download <URL>`, `screenshot <URL> [--width N]`, `trends [REGION]`, `post "<TEXT>"`.
- **Listing `CatalogGrid` View (`ListingViewMode`):**
  - Listing routes (`HomeTimeline`, `UserProfile`, `Search`, `Bookmarks`, `List`) support toggling between `Stream` (default) and `Catalog` via `V` (`SharedStreamAction::ToggleCatalog`) or the toolbar `Catalog` toggle button; `ConversationThread` and `Trends` always stay in `Stream` mode.
  - Configurable default in `XSettings::default_listing_view_mode` (`Stream` | `Catalog`) under **Reading → Default Listing Layout**.
  - Renders `XPost` items via the shared left-aligned `CatalogGrid` renderer across all native frontends with `Linear` (default) / 2D `VimGrid` (`h`/`j`/`k`/`l`) stepping (`step_catalog_grid`, toggled per tab via `Alt+Shift+g` or configured in Appearance → Card Layout), `[count]g`/`G` absolute jumps, click/`Enter` thread open, middle-click/Ctrl-click background thread open, and an inline clickable & keyboard-focusable `Load More Posts` final tile (`Enter` or click to load next page) when more pages exist.
