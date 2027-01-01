# Inline YouTube & X Link Embeds — Primary-Source Research

**Date:** 2027-01-01  
**Scope:** Inline metadata, titles, thumbnails, and playback/navigation for YouTube and X (`x.com` / `twitter.com`) URLs embedded in post bodies across `ChanPlugin` (all `ChanSite`s: 4chan, 8chan.moe, umigalaxy.com, custom sites) and potentially shared `UniversalCard` / `StreamCardSpec` surfaces.  
**Methodology:** Direct public HTTP probes (`curl` / Python `urllib` with standard GET/HEAD, zero auth/CAPTCHA bypass) combined with primary-source inspection of the `scry` workspace.

---

## 1. YouTube Primary Endpoints & URL Formats

### 1.1 Public oEmbed Endpoint (`https://www.youtube.com/oembed`)

Directly probed on `2027-01-01` via `GET https://www.youtube.com/oembed?url=<encoded>&format=json`.

#### Valid Video Response (`dQw4w9WgXcQ`)
- **HTTP Status:** `HTTP/2 200`
- **Observed Response Headers:**
  - `content-type: application/json`
  - `vary: X-Origin`, `vary: Referer`, `vary: Origin,Accept-Encoding`
  - `x-frame-options: SAMEORIGIN`
  - `x-content-type-options: nosniff`
  - **Notable omission:** No `Cache-Control` or `ETag` header is returned; clients must apply their own local TTL/caching policy.
- **Exact Observed JSON Payload:**
  ```json
  {
    "title": "Rick Astley - Never Gonna Give You Up (Official Video) (4K Remaster)",
    "author_name": "Rick Astley",
    "author_url": "https://www.youtube.com/@RickAstleyYT",
    "type": "video",
    "height": 113,
    "width": 200,
    "version": "1.0",
    "provider_name": "YouTube",
    "provider_url": "https://www.youtube.com/",
    "thumbnail_height": 360,
    "thumbnail_width": 480,
    "thumbnail_url": "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg",
    "html": "<iframe width=\"200\" height=\"113\" src=\"https://www.youtube.com/embed/dQw4w9WgXcQ?feature=oembed\" ...></iframe>"
  }
  ```
- Optional query params `&maxwidth=320&maxheight=180` scale `width`/`height` in the iframe response (`320x180`), while `thumbnail_url` remains `hqdefault.jpg` (`480x360`).

#### URL Variants Accepted by YouTube oEmbed
All tested forms returned `HTTP/2 200` with identical metadata:
- `https://www.youtube.com/watch?v=dQw4w9WgXcQ` → `200`
- `https://youtu.be/dQw4w9WgXcQ` → `200`
- `https://www.youtube.com/shorts/dQw4w9WgXcQ` → `200`
- `https://www.youtube.com/live/dQw4w9WgXcQ` → `200`
- `https://m.youtube.com/watch?v=dQw4w9WgXcQ` → `200`
- `https://music.youtube.com/watch?v=dQw4w9WgXcQ` → `200`
- `https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s` (URL-encoded `%26t=42s`) → `200`

Canonicalizing to `https://www.youtube.com/watch?v={id}` before querying oEmbed ensures cache-key deduplication across all variants (and avoids leaking extra query parameters such as tracking `?si=...`).

#### Deleted / Invalid / Private Video Behavior
Probed with `url=https://www.youtube.com/watch?v=00000000000&format=json`:
- **HTTP Status:** `HTTP/2 404`
- **Headers:** `content-type: application/json; charset=UTF-8`
- **Body:** Plain text `Not Found` (**not valid JSON** despite the `application/json` header).
- Note: Private or embedding-disabled videos return `401 Unauthorized` or `403 Forbidden` (plain text). Parsers must check `status == 200` before `serde_json::from_slice`.

### 1.2 Static Thumbnail CDN (`https://i.ytimg.com/vi/{id}/{tier}.jpg`)

Directly probed on `2027-01-01` (status, headers, byte size, and JPEG SOF0/SOF2 pixel dimensions):

| Tier | URL | Status | Dimensions | Aspect | Bytes | Cache Headers | Notes |
|---|---|---|---|---|---|---|---|
| `mqdefault.jpg` | `.../vi/dQw4w9WgXcQ/mqdefault.jpg` | `200` | `320×180` | **16:9** | `10,303` | `cache-control: public, max-age=7200`, `etag` | **Best default for compact inline cards** — true 16:9 with no black letterbox bars |
| `hqdefault.jpg` | `.../vi/dQw4w9WgXcQ/hqdefault.jpg` | `200` | `480×360` | 4:3 | `21,011` | `cache-control: public, max-age=7200`, `etag` | Returned by oEmbed `thumbnail_url`; contains black top/bottom letterbox bars on 16:9 videos |
| `sddefault.jpg` | `.../vi/dQw4w9WgXcQ/sddefault.jpg` | `200` | `640×480` | 4:3 | `31,029` | `cache-control: public, max-age=7200` | Not guaranteed for all older videos |
| `maxresdefault.jpg` | `.../vi/dQw4w9WgXcQ/maxresdefault.jpg` | `200` | `1280×720` | 16:9 | `65,324` | `cache-control: public, max-age=7200` | Often `404` on SD/older uploads |
| **Invalid ID** | `.../vi/00000000000/mqdefault.jpg` | **`404`** | *(placeholder)* | — | `1,097` | `cache-control: public, max-age=30`, `content-type: image/jpeg` | **Critical gotcha:** returns a valid 1,097-byte grey placeholder JPEG on `404`! Must reject non-200 status before magic-byte sniffing. |

### 1.3 Canonical YouTube URL Parsing Specification

Recognized hosts (case-insensitive, `http://` or `https://` in post text, normalized to `https://` for fetches):
- `youtube.com`, `www.youtube.com`, `m.youtube.com`, `music.youtube.com`, `youtube-nocookie.com`, `www.youtube-nocookie.com`
- `youtu.be`, `www.youtu.be`

Recognized path patterns yielding an 11-character video ID (`[A-Za-z0-9_-]{11}`):
1. `/watch` with query parameter `v=<id>`
2. `youtu.be/<id>`
3. `/shorts/<id>`
4. `/live/<id>`
5. `/embed/<id>` (or `/v/<id>`)

Optional timestamp preservation (for playback / deep-link display, excluded from oEmbed cache key):
- Query params `t=` or `start=`, or fragment `#t=`: supports integer seconds (`t=90`, `t=90s`) and compound durations (`t=1h2m3s`, `t=2m30s`).

---

## 2. X (`x.com` / `twitter.com`) Primary Endpoints & URL Formats

### 2.1 Public oEmbed Endpoint (`https://publish.x.com/oembed`)

Directly probed on `2027-01-01`:

- **Redirect note:** `GET https://publish.twitter.com/oembed?url=...&omit_script=true` returns `HTTP/2 301` → `location: https://publish.x.com/oembed?url=...&omit_script=true`. Calling **`https://publish.x.com/oembed`** directly saves a round-trip and avoids cross-host redirects (`publish.twitter.com` → `publish.x.com`).
- **Valid Tweet Response (`https://x.com/jack/status/20`):**
  - **HTTP Status:** `HTTP/2 200`
  - **Observed Response Headers:**
    - `content-type: application/json; charset=utf-8`
    - `cache-control: must-revalidate, max-age=3153600000`
    - `content-disposition: attachment; filename=json.json`
    - `x-frame-options: SAMEORIGIN`, `x-content-type-options: nosniff`
    - **Tracking cookies emitted:** Sets 5 cookies (`guest_id`, `guest_id_marketing`, `guest_id_ads`, `personalization_id`, `__cf_bm` on `.x.com`). A cookieless HTTP client (`build_public_cookieless_client_with_proxy`) **must ignore and never persist or send** these cookies.
  - **Exact Observed JSON Payload:**
    ```json
    {
      "url": "https://x.com/jack/status/20",
      "author_name": "jack",
      "author_url": "https://x.com/jack",
      "html": "<blockquote class=\"twitter-tweet\"><p lang=\"en\" dir=\"ltr\">just setting up my twttr</p>&mdash; jack (@jack) <a href=\"https://x.com/jack/status/20?ref_src=twsrc%5Etfw\">March 21, 2006</a></blockquote>\n\n",
      "width": 550,
      "height": null,
      "type": "rich",
      "cache_age": "3153600000",
      "provider_name": "X",
      "provider_url": "https://x.com",
      "version": "1.0"
    }
    ```
- **URL Path Normalization Behavior (Directly Verified):**
  - `https://x.com/jack/status/20` → `200 OK`
  - `https://twitter.com/jack/status/20` → `200 OK` (canonicalizes `url` to `https://x.com/...`)
  - `https://x.com/i/status/20` → `200 OK`
  - `https://x.com/any/status/20` (arbitrary handle) → `200 OK` (resolves canonical `author_name`/`author_url`)
  - **`https://x.com/i/web/status/20` → `404 Not Found` (HTML error page!)** — Parsers **must** rewrite `/i/web/status/{id}` → `https://x.com/i/status/{id}` before querying `publish.x.com/oembed`.
- **Deleted / Nonexistent / Protected Tweet Behavior:**
  - `GET` with nonexistent status ID (`9999999999999999999`) returns `HTTP/2 404` with `content-type: text/html;charset=utf-8` (full X HTML error page, **not JSON**).
  - `HEAD` returns `HTTP/2 405 Method Not Allowed`.
- **Metadata Limitations of X oEmbed:**
  - Provides: canonical `url`, `author_name`, `author_url` (yielding `@handle`), tweet text inside `<p ...>...</p>` (HTML-escaped, with `<br>` and `<a>` links), and human-readable date string in the trailing `<a>`.
  - Does **not** provide: avatar image URL, attached photo/video thumbnails (`pbs.twimg.com`), engagement metrics, or quoted-tweet text.

### 2.2 X Syndication Endpoint (`cdn.syndication.twimg.com/tweet-result`)

Probed on `2027-01-01` using both a placeholder token and the exact base-36 `Math.PI` token algorithm implemented in `crates/scry-plugin-x/src/client/conversation.rs:26-66` (`compute_syndication_token`):
- `GET https://cdn.syndication.twimg.com/tweet-result?id=20&token=6dq1` → **`HTTP/2 403 Forbidden`** (`{"error":"Forbidden."}`, `access-control-allow-origin: https://platform.twitter.com`, `cache-control: private, no-store, max-age=0`).
- `GET https://cdn.syndication.twimg.com/tweet-result?id=1546590290049642496&token=3qyr8oa89mancb6` → **`HTTP/2 403 Forbidden`**.
- **Conclusion:** Unauthenticated `cdn.syndication.twimg.com/tweet-result` is currently returning `403 Forbidden` from this network environment. **`https://publish.x.com/oembed` is the only reliable zero-auth, zero-cookie public endpoint** for lightweight inline X link previews.

### 2.3 Canonical X Status URL Parsing Specification

Recognized hosts (case-insensitive):
- `x.com`, `www.x.com`, `mobile.x.com`
- `twitter.com`, `www.twitter.com`, `mobile.twitter.com`
- Optional mirror/proxy domains (if user-configurable or explicitly opted-in, e.g. `fxtwitter.com`, `vxtwitter.com`, `fixupx.com` — **only** for parsing the status ID to query official `publish.x.com/oembed`, never fetching third-party mirror servers unless allowlisted).

Recognized path patterns yielding numeric `status_id: u64`:
- `/{handle}/status/{id}` (and `/statuses/{id}`)
- `/i/status/{id}`
- `/i/web/status/{id}` → normalize to `https://x.com/i/status/{id}` for oEmbed!

### 2.4 Decoupling from `XPlugin` (`crates/scry-plugin-x/`)

- `XPlugin` maintains its own authenticated/guest `XClient` (`crates/scry-plugin-x/src/client/endpoints.rs:1-216`, `conversation.rs:1345-1445`) and two-tier SQLite `XStore` (`crates/scry-plugin-x/src/model/store.rs:1-90`, `x_store.db` + `media/{thumbs,orig}/`).
- Per `CODING_STANDARDS.md` §2, plugins **never** depend on each other; shared contracts live in `scry-core`, `scry-plugin-sdk`, and `scry-runtime`.
- **Zero-coupling navigation already works:** When `ChanPlugin` emits `CrossUrlRequest { source_tab, url, mode: CrossUrlMode::OpenChild }` (currently done for `ResolvedQuote::Url` at `crates/scry-plugin-chan/src/core/update/post_stream.rs:1190-1197`), `scry-runtime` (`crates/scry-runtime/src/shell_core/workspace.rs:991-1025`) calls `resolve_url_to_nav(...)`. If `XPlugin` is enabled, clicking an X embed card automatically opens the full tweet/thread natively in a child `XPlugin` tab (inheriting `PrivateTab` state!), and in standalone `scry-chan` it cleanly falls back to the OS browser.

---

## 3. Existing `scry` Infrastructure to Reuse

### 3.1 Post Body URL Parsing & Rich Text
- **`crates/scry-core/src/rich_text.rs`:** Provides `scan_url_ranges` (lines 422–466), `tokenize_entities` (lines 471–616), `decode_html_entities` (lines 620–680 — directly reusable for unescaping X oEmbed `<blockquote>` text), and `RichTextSpan<Link>`.
- **`crates/scry-plugin-chan/src/model/api/post.rs:3635-3745`:** `build_comment_rich_spans_with_math` already extracts every `http(s)://` URL in post bodies (across 4chan, 8chan.moe, umigalaxy.com, and custom `ChanSite`s) as `CommentToken::Url` → `RichTextSpan::link(text, QuoteTarget::Url(url))`.
- **`crates/scry-plugin-chan/src/model/soundpost.rs:1-290`:** Provides the exact reference design for strict HTTPS-only allowlisted third-party fetches (`DEFAULT_SOUNDPOST_TRUSTED_HOSTS`, `is_forbidden_hostname`, `validate_soundpost_url`, `allow_loopback_http` for sandboxed tests).

### 3.2 Shared Card Specs (`UniversalCard` & `StreamCardSpec`)
- **`crates/scry-core/src/stream_page.rs:342-375`:** `StreamCardSpec<M>` **already defines** `pub embeds: Vec<StreamEmbedSpec<M>>` (currently `{ label, url, on_click }`), rendered as clickable pills in `crates/scry-iced/src/standard_view.rs:1741-1780` and `crates/scry-egui/src/standard_view.rs:1349-1380` (with `stream_embed_hint_id` HintMode support at `stream_page.rs:47-50`, currently used by `ForumPlugin` at `crates/scry-plugin-forum/src/core/page_spec.rs:106-119`).
- **`crates/scry-core/src/universal_card.rs:975-1025` & `crates/scry-plugin-chan/src/core/geometry.rs:699-815`:** `ChanPlugin` renders `PostCard`s directly via `UniversalCard` + `UniversalCardSpec`, using `extra_children_height: f32` for deterministic virtualization height estimation in `VirtualStream`.
- **Reuse path:** Defining a toolkit-free `LinkEmbedCardSpec` (or enriching `StreamEmbedSpec` with optional `provider`, `title`, `subtitle`, `excerpt`, `thumbnail: Option<MediaKey>`, `timestamp_label`, `state: Unloaded | Loading | Loaded | Failed`) in `scry-core` lets `ChanPlugin` (`UniversalCard`) and `StandardPluginView` plugins (`Forum`, `Reddit`, `HN`, `RSS`) share the same compact embed card component, height estimation, HintMode IDs, and `for_screenshot` rules.

### 3.3 HTTP, Rate Limiting, Proxy, Media Hydration & Playback
- **Checked Cookieless HTTP (`crates/scry-plugin-sdk/src/http.rs:400-515`):**
  - `build_public_cookieless_client_with_proxy` enforces `ProxyPolicy` (fail-closed on invalid manual proxy), disables automatic redirects (`Policy::none()`), enforces DNS-pinned SSRF checks (`is_non_public_ip`), and **skips local DNS resolution under `ProxyMode::Manual`** to prevent DNS leaks.
  - `read_response_bytes_capped` (`http.rs:495-515`) enforces hard byte caps on oEmbed JSON and thumbnail downloads.
- **Rate Limiting & Coalescing (`crates/scry-plugin-sdk/src/rate_limiter.rs:1-160`):**
  - `EndpointRateLimiter` provides two-lane (`Interactive` ahead of `Background`) pacing, colon-prefixed bucket overrides (e.g., `embed:youtube_oembed`, `embed:youtube_thumb`, `embed:x_oembed`), `429`/`503` backoff, and in-flight coalescing so duplicate links in a thread only issue one network fetch.
- **Magic-Byte Verification & `PrivateTab` Isolation:**
  - `crates/scry-plugin-sdk/src/verified_io.rs:412, 500` (`sniff_media_format`, `verify_media_payload`) validates downloaded JPEG/PNG/WebP thumbnails.
  - `crates/scry-plugin-sdk/src/document_store.rs:633-680` (`HashedMediaDir`) provides SHA-256 URL-hashed, magic-byte verified `0600` atomic media persistence.
  - `crates/scry-plugin-sdk/src/media_hydration.rs:1-180` (`resolve_media_key`, `seed_persisted_disk_media_urls`, `plan_missing_media_urls`) enforces `MediaKey::Ephemeral` (RAM-only) whenever `is_private == true`.
- **YouTube Playback (`crates/scry-plugin-sdk/src/player.rs:144-160, 712-760`):**
  - `ExternalMediaPlayer::play_url(url, is_sandboxed)` already launches remote `http(s)://` URLs directly in `mpv` / configured custom player (with `ProxyPolicy` env propagation and fail-closed validation, plus `TestSandbox` gating).
  - `download_with_yt_dlp_blocking_with_proxy` already handles `yt-dlp` staging with `0700` ephemeral dirs, `PrivateTab` tmpfs cleanup, and `--proxy` propagation.

### 3.4 `ArchiveStore`, `RollingCache`, & `PostScreenshot`
- **`crates/scry-plugin-chan/src/model/archive_store.rs:1-160, 512-535, 820-845`:** Permanent threads live under `{storage_dir}/{site}/{board}/{YYYY-MM}/{thread}/` (with raw `thread.json` and `screenshots/`), while temporary browsing uses `{storage_dir}/rolling_cache/`.
- **Clean separation:** Raw `thread.json` should remain faithful to the imageboard API payload (no mutating post JSON with third-party oEmbed data). Embed metadata + thumbnails should use a dedicated bounded cache (e.g., `<data_dir>/embed_cache/` or plugin rolling cache) with TTL eviction, and optionally snapshot into a pinned `ThreadArchive` if offline embed archival is desired.
- **`PostScreenshot` (`for_screenshot: true`):** Per `CODING_STANDARDS.md` §4, `view()` must stay pure (never trigger network fetches). Already-hydrated embeds render cleanly (thumbnail + title + author/text) while suppressing interactive hover/play/retry chrome.

---

## 4. Privacy, Security, & Performance Trade-Offs

1. **Third-Party Tracking & IP Correlation Leak (Highest Privacy Risk):**
   - Imageboard threads contain untrusted user-posted URLs. Automatically fetching YouTube oEmbed / `i.ytimg.com` or `publish.x.com` on thread open leaks the user's IP (unless proxied) and browsing activity to Google/X, and allows a malicious poster to craft a unique unlisted video/tweet ID to correlate readers.
   - **Mitigation:** Gate behind an explicit user policy (`Off` | `ClickToLoad` | `AutoLoad`), route **all** embed fetches through the active `ProxyPolicy` + cookieless client + `EndpointRateLimiter`, and strip tracking query params (`?si=`, `?s=`, `?t=` on X) before fetching.
2. **Strict Host Allowlisting & SSRF Protection:**
   - Hard-allowlist outbound embed hosts:
     - YouTube metadata: `www.youtube.com` (`/oembed` only)
     - YouTube thumbnails: `i.ytimg.com` (`/vi/{11-char-id}/mqdefault.jpg` or `hqdefault.jpg` only)
     - X metadata: `publish.x.com` (`/oembed` only; avoids `publish.twitter.com` 301 hop)
   - Use `build_public_cookieless_client_with_proxy` (`Policy::none()`, DNS-pinned `is_non_public_ip` check, no cookies sent or stored).
3. **Bounded Payloads & Card Density Caps (DoS / Layout Stability):**
   - Cap oEmbed JSON responses at `64 KiB` and thumbnails at `2 MiB` via `read_response_bytes_capped`.
   - Cap inline embeds rendered per post (e.g., max `3`–`4` unique deduplicated embeds per post) to prevent link-spam posts from bloating `VirtualStream` card heights.
   - Validate `status == 200` **before** `verify_media_payload` (essential to reject YouTube's `404` grey placeholder JPEG and X's `404` HTML error page).
4. **`PrivateTab` Zero-Disk-Write Isolation:**
   - When `is_private == true`, never read from or write to on-disk embed metadata or thumbnail caches; store metadata in tab-scoped RAM and thumbnails in `MediaStore` under `MediaKey::Ephemeral(...)`, evicted on tab close.
5. **Non-Blocking UI & Deterministic Geometry:**
   - Reserve a fixed compact height for embed cards (e.g., `Unloaded`/`Loading` stub vs `Loaded` compact row with fixed `120×68` 16:9 thumbnail box for YouTube and bounded 2–4 line quote box for X) so `UniversalCardSpec` height estimation stays drift-free and avoids scroll jitter when async metadata resolves.
