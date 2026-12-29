# 11 — Plugin Specification: `reddit` (Read-Only Reddit Reader & Archiver)

- **Plugin ID:** `"reddit"`
- **Icon:** `"👽"`
- **Cookie Domain:** `reddit.com` (aliases: `www.reddit.com`, `old.reddit.com`, `sh.reddit.com`, `np.reddit.com`, `m.reddit.com`, `oauth.reddit.com`; access cookies: `cf_clearance`, `edgebucket`, `over18`).

---

## 1. Supported Routes & Shorthands

Accepted hosts: `reddit.com`, `www.reddit.com`, `old.reddit.com`, `new.reddit.com`, `np.reddit.com`, `m.reddit.com`, `sh.reddit.com`, plus `redd.it/<submission_id>`.
Accepted shorthands: `r/<sub>[/sort]`, `/r/<sub>[/sort]` (including multireddits like `r/rust+programming`), `u/<name>`, `/u/<name>`, `user/<name>`, `/user/<name>`, and `r:<path>` via `ShortProtocol`.

| Route Variant | Parameters |
|---|---|
| `Subreddit` | `subreddit` (root `/` defaults to `"popular"`), `sort`: `Hot \| New \| Top \| Rising`, `time`: `Hour \| Day \| Week \| Month \| Year \| All \| null` |
| `Thread` | `subreddit`, `submission_id`, `slug?`, `comment_id?`, `sort`: `Best (confidence) \| Top \| New \| Controversial \| Old \| Qa \| null` |
| `User` | `username`, `tab`: `Overview \| Submitted \| Comments`, `sort`, `time` |
| `Search` | `query`, `subreddit?`, `sort`: `Relevance \| Hot \| Top \| New \| Comments`, `time` |

---

## 2. Wire Protocol (HTML Scraper + JSON Endpoints)

Default base URL: `https://www.reddit.com`.

### 2.1 Subreddit Listings (HTML-First with JSON Fallback)
- Primary fetch: `GET https://old.reddit.com/r/{sub}/{sort}/[?t={time}][&count=25&after={cursor}]`.
- Parser (`parse_subreddit_html`) supports **both** HTML dialects without a webview:
  1. **Shreddit SSR HTML:** `<shreddit-post ...>` elements (skipping `is-promoted`/`promoted`) + `more-posts-cursor` / `faceplate-partial` pagination cursors.
  2. **Old Reddit HTML:** `<div class="... thing ..." data-fullname="t3_...">` elements + `next-button` `after=` pagination links.
- If the response body is JSON (e.g., from a local mock or direct JSON endpoint), falls back cleanly to standard Reddit Listing JSON parsing.

### 2.2 JSON Endpoints (`raw_json=1`)
- **Subreddit JSON helper:** `{base}/r/{sub}/{sort}.json?raw_json=1&limit=25[&t={time}][&after={cursor}]`
- **Thread + Comments:** `{base}/r/{sub}/comments/{id}[/_/{comment_id}].json?raw_json=1[&sort={sort}]` (returns 2-element JSON array `[submission_listing, comments_listing]`)
- **User Profile:** `{base}/user/{user}/{tab}.json?raw_json=1&sort={sort}&limit=25[&t={time}][&after={cursor}]`
- **Search:** `{base}[/r/{sub}]/search.json?raw_json=1&q={q}[&restrict_sr=1]&sort={sort}&limit=25[&t={time}][&after={cursor}]`
- **`more` Comment Expansion:** `GET {base}/api/morechildren.json?api_type=json&raw_json=1&link_id={t3_id}&children={id1,id2,...}` (batched up to **50** IDs per request).
- **Subreddit Info (`ContextSidebar`):** `GET {base}/r/{sub}/about.json?raw_json=1` and best-effort `GET {base}/r/{sub}/about/rules.json?raw_json=1` (rate-limited via `reddit:subreddit_about` / `reddit:subreddit_rules`).

---

## 3. Comment Tree & Media Normalization

### Comment Tree (`RedditCommentTree`)
- Tree nodes are either `Comment { comment, replies[] }` or `More { id, parent_id, depth, count, children_ids[] }`.
- Expanding a `More` stub parses `json.data.things` (`t1` comments + nested `more` stubs), reconstructs parent-child hierarchy via `parent_id`, recomputes depths recursively, and splices the new nodes in place of the stub.
- Supports two stream projections (default: **Chronological / Flat**, toggled per-tab with `v` or globally via `thread_view_mode`):
  1. **Threaded DFS (`flatten_visible(collapsed_ids)`):** Pre-order traversal honoring collapsed branches (displaying hidden descendant counts) and navigated via `h`/`l`/`H`/`L`/`c`/`C` (`c` toggles the currently focused comment; `C` / `Shift+c` always toggles its top-level root comment; on OP both toggle all top-level comments; `H` jumps directly back to the root top-level comment; `L` uncollapses locally loaded descendants under the focused comment without triggering network fetches, capped at `150` nodes). Pressing `h` (`NestParent`) on a nested reply jumps to its parent comment; pressing `h` on a top-level comment (`depth == 0`) stays on that comment rather than jumping to the OP, whereas pressing `k` (`Prev`) on the first top-level comment returns to the OP (`item_key == 0`) and `g` jumps to OP from anywhere. Root comment containers with nested replies widen into unused viewport space (up to the available stream width) so nested replies retain readable widths; once a reply reaches `max_comment_indent_depth` or the readable width floor (`360px * font_scale`), deeper replies flatten vertically below their parent at the same width instead of squeezing narrower or laying out side-by-side.
  2. **Chronological (`flatten_chronological()`):** Flat sort by `(created_utc, id)` with Chan/X-style on-demand inline reply nesting (`flat_expanded_replies`, up to depth `6`). Clicking a comment's `💬 N replies` / `▾ N replies` footer pill (`ToggleFlatReplies`), pressing `c` (`TogglePostNesting`), or pressing `l` (`NestChild`) expands/collapses direct replies inline beneath that comment; `C` (`Shift+c`, `ToggleRootNesting`) always toggles the root comment's inline replies (restoring focus to the root when collapsing from inside a nested child), `d` (`CloseNested`) dismisses the focused inline branch or collapses an expanded top-level comment, `h` (`NestParent`) steps up to the inline parent (or jumps to the chronological parent comment at depth 0), `H` (`NestRoot`) returns directly to the root comment, and `L` (`NestExpandSubtree`) expands all locally loaded descendant replies breadth-first (zero network fetches, capped at `150` nodes).
- **Thread Media Activation (`o` / `Enter`):** Inside a thread, activating (`SharedStreamAction::Activate`) any focused card (OP or comment) that has playable video or inline image/GIF/gallery media reveals NSFW/spoiler blur first, plays `Video` media in the external player, or toggles inline expansion for `Image`/`Gallery`/comment GIF media (with `ScrollSlot::Media` + `ScrollAlignMode::ExpandedMedia` viewport alignment on expand, zoom, and async `MediaFetched` completion, plus a `40ms` animation frame tick while any GIF is expanded). `ExternalLink` posts continue to open their external URL in the browser.
- **Markdown Normalization:** Comment and self-text bodies are parsed through shared `parse_markdown_spans`, which unescapes CommonMark ASCII punctuation backslash escapes (`\>`, `\*`, `\\`, etc., while preserving backslashes inside inline/fenced code and before non-punctuation characters) and strips stray `U+FFFC` (Object Replacement Character) markers copied from rich-text editors.
- **Comment Inline Media:** Extracts `comment.data.media_metadata` (`s.gif` / `s.u`, preview `p.last()`) and body tokens `![gif](giphy|<ID>)` → `https://media.giphy.com/media/{id}/giphy.gif` (thumb `200w.gif`) and `![img](<media_id>)`.
- **Media Fetch Headers:** Media byte fetches reuse the imported `reddit.com` browser `User-Agent` (when present) and send `Accept: image/webp,image/png,image/jpeg,image/gif,image/*;q=0.8,*/*;q=0.5` plus `Referer: https://www.reddit.com/` without forwarding account session cookies.

### Submission Media Classification (`RedditMediaKind`)
Classified in strict priority order (preserving `crosspost` metadata from `crosspost_parent_list[0]`):
1. **`Video` (native / crosspost):** `is_video` or `secure_media.reddit_video` / `media.reddit_video` (falling back to `crosspost_parent_list[0].{secure_media,media}.reddit_video`) with `fallback_url`, `dash_url`, `poster_url`, `duration`, `width`, `height`.
2. **`Gallery`:** `is_gallery` — iterates `gallery_data.items` in order, resolving each `media_id` via `media_metadata[media_id]` (`s.u`/`s.gif`, `p.last().u` thumb, `s.x`/`s.y`, `caption`); falls back to `ExternalLink` if empty. Supports per-attachment `{`/`}` focus cycling with an inline sub-focus ring across all frontends, per-attachment inline expand (`e`, `o` in thread, or tile click), per-attachment 1:1 zoom (`z`), all-post-attachments expand (`Alt+e`), all-stream-attachments expand (`E`), and a 4-tile sliding page window (`(active_idx / 4) * 4`) so galleries with >4 images remain browsable inline via `{`/`}`.
3. **`SelfText`:** `is_self == true`.
4. **`Image`:** Giphy URL resolution, direct image extension (`.jpg`/`.jpeg`/`.png`/`.gif`/`.webp`), or `domain == "i.redd.it"`.
5. **`Video` (preview / `.gifv` / RedGIFs):** `preview.reddit_video_preview` (or `crosspost_parent_list[0].preview.reddit_video_preview`), Imgur `.gifv` → `https://i.imgur.com/<id>.mp4` (`resolve_imgur_gifv_mp4`), or RedGIFs `watch/`/`ifr/` URLs (`is_redgifs_video_url`) — matched identically in JSON parsing and HTML subreddit scraping (`infer_shreddit_media`).
6. **`ExternalLink`:** Fallback with `url`, `domain`, `thumb_url`.

---

## 4. SQLite Schema (`<data_dir>/plugins/reddit/reddit_store.sqlite`)

Mode `0600`, WAL. Archived media is stored in `<data_dir>/plugins/reddit/media/`; rolling media in `<rolling_cache_root>/reddit/`.

```sql
CREATE TABLE IF NOT EXISTS reddit_listings (
    cache_key TEXT PRIMARY KEY,
    payload_json TEXT NOT NULL,
    cached_at_unix INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS reddit_threads (
    submission_id TEXT PRIMARY KEY,
    subreddit TEXT NOT NULL,
    title TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0,
    full_media_archived INTEGER NOT NULL DEFAULT 0,
    cached_at_unix INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_reddit_threads_archived_ts
    ON reddit_threads (archived, cached_at_unix DESC);

CREATE TABLE IF NOT EXISTS reddit_media (
    url_hash TEXT PRIMARY KEY,
    submission_id TEXT,
    rel_path TEXT NOT NULL,
    byte_len INTEGER NOT NULL,
    cached_at_unix INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_reddit_media_submission
    ON reddit_media (submission_id);

CREATE TABLE IF NOT EXISTS reddit_subreddit_info (
    subreddit_lower TEXT PRIMARY KEY,
    payload_json TEXT NOT NULL,
    cached_at_unix INTEGER NOT NULL
);
```

### Subreddit Info `ContextSidebar` Panel

- On single-subreddit `RedditRoute::Subreddit` and `RedditRoute::Thread` routes (excluding synthetic feeds such as `all`, `popular`, `friends`, or multi-subreddits containing `+`), `RedditPlugin` offers a `ContextSidebar` `InfoCard` panel (`id: "reddit_subreddit_info"`, `slot: Content`). `ThreadMinimap` (`slot: SlimRail`) is offered on thread routes and omitted on `RedditRoute::Subreddit` listings.
- **Lazy Non-Blocking Fetch:** Triggered via `on_context_sidebar_visible` only when `ContextSidebar` is open (zero GUI-thread disk or network I/O). Normal tabs check `reddit_subreddit_info` in SQLite off-thread first (fresh within 24 hours) before fetching `/r/<sub>/about.json?raw_json=1` and best-effort `/r/<sub>/about/rules.json?raw_json=1` through `EndpointRateLimiter` and persisting back to SQLite.
- **`PrivateTab` Isolation:** Private tabs skip SQLite completely (zero disk reads or writes), keep fetched subreddit metadata strictly in RAM (`private_subreddit_info_cache`), respect `PrivateTab` cookie scoping, and purge all cached entries on `AllPrivateClosed`.
- **Interactivity:** Displays subreddit name/title, NSFW badge, member/online/created stat pills, rich-text About/Sidebar description with clickable `r/...`, `u/...`, and web links (opening in-app tabs or delegating via `CrossUrlRequest`), collapsible rule accordions, and a manual Refresh button.

---

## 5. CLI Subcommands

- `scry reddit import-cookies [--from-browser [<BROWSER[:PROFILE]|DIR>] | --file <PATH> | --raw <INPUT> | <INPUT>] [--domain <DOMAIN>]` — Import optional Reddit session cookies into the plugin's `0600` cookie store.
- `scry reddit download <URL>` — Archive a Reddit thread (metadata + media).
- `scry reddit screenshot <URL> [--width N]` — Render offscreen PNG of a Reddit submission/thread.
- **Listing `CatalogGrid` View (`ListingViewMode`):**
  - Listing routes (`Subreddit`, `User`, `Search`) support toggling between `Stream` (default) and `Catalog` via `V` (`SharedStreamAction::ToggleCatalog`) or the toolbar `Catalog` toggle button; `RedditRoute::Thread` always stays in `Stream` mode (where `v` toggles `Flat` ↔ `Threaded`).
  - Configurable default in `RedditSettings::default_listing_view_mode` (`Stream` | `Catalog`) under **Reading → Default Listing Layout**.
  - Renders `RedditSubmission` items via the shared left-aligned `CatalogGrid` renderer across all native frontends with normal-weight titles (`title_normal_weight: true`), link-accent coloring (`teaser_is_link: true`) for external link/domain teasers, `Linear` (default) / 2D `VimGrid` (`h`/`j`/`k`/`l`) stepping (`step_catalog_grid`, toggled per tab via `Alt+Shift+g` or configured in Appearance → Card Layout), click/`Enter` thread open, middle-click/Ctrl-click background thread open, NSFW/spoiler blur, sticky indicators, and an inline clickable & keyboard-focusable `Load more` final tile (`Enter` or click to load next page) when more pages exist.
