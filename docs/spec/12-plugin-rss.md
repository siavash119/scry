# 12 — Plugin Specification: `rss` (RSS 2.0 / Atom 1.0 / JSON Feed 1.1 & OPML)

- **Plugin ID:** `"rss"`
- **Icon:** `"📰"`

---

## 1. Supported Routes

| Route Variant | Accepted Patterns | Canonical URI |
|---|---|---|
| `Subscriptions` | `rss://subscriptions`, `rss://subscriptions/`, `rss:subscriptions`, `feed:subscriptions` | `rss://subscriptions` |
| `Article` | `rss://article?feed=<url>&id=<entry_id>`, `rss:article?feed=<url>&id=<entry_id>` | `rss://article?feed=<url>&id=<entry_id>` |
| `Feed` | `rss:<url>`, `rss://<url>`, `feed:<url>`, `feed://<url>` (bare host normalized to `https://...`), OR direct `http(s)://` URLs whose path ends with `.rss`, `.atom`, `.xml`, `/feed`, `/feed/`, `/rss`, `/rss/`, `/atom`, `/atom/`, `/feed.json`, `/index.xml` | `rss:<url>` |

---

## 2. Feed Parsing, HTML Autodiscovery & OPML

### Supported Syndication Formats
- **RSS 2.0** (and RSS 0.9x/1.0)
- **Atom 1.0**
- **JSON Feed 1.1**

### Stable Entry Key Derivation
Every feed entry derives a deterministic 64-bit stream key:
```
entry_key = clamp_stream_item_key(uint64_be(SHA-256(feed_url || 0x00 || entry_id)[0..8]))
```
(Guarantees stable focus, selection, and read-state across refreshes.)

### Entry Media Extraction Order
1. `media:content` / `media:thumbnail`
2. Link with `rel="enclosure"` and an image MIME type or image file extension
3. First `<img src="...">` inside `content` or `summary` HTML

### HTML Feed Autodiscovery
If direct feed parsing fails and the response body is HTML, scan `<link rel="alternate" type="..." href="...">` for MIME types:
- `application/rss+xml`
- `application/atom+xml`
- `application/feed+json`
- `application/json`
- `text/xml`
- `application/xml`
Resolve the first discovered `href` relative to the page URL and fetch it as the feed.

### HTTP Validators (`ETag` / `Last-Modified`)
- Response headers `ETag` and `Last-Modified` are extracted on every fetch and persisted in both `feeds` and `subscriptions` tables (preserving existing non-null values via `COALESCE`).
- *(Note: implementations MAY optionally send `If-None-Match` / `If-Modified-Since` and treat `HTTP 304 Not Modified` as a no-op refresh; the reference client currently performs unconditional `GET` while storing the validator headers.)*

### OPML 1.0 / 2.0 Import & Export
- **Import (`parse_opml`):** Parses XML `<outline>` trees, tracking nested folder names as `category`, skipping XML comments and CDATA, and decoding standard XML entities (`&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`, `&#NNN;`, `&#xHHH;`) into `{ title, xml_url, html_url, category }`.
- **Export (`export_opml`):** Emits `<opml version="2.0">` grouping subscriptions by `category` into nested `<outline>` folders with `type="rss"`, `text`, `title`, `xmlUrl`, and optional `htmlUrl`.

---

## 3. SQLite Schema (`<data_dir>/plugins/rss/rss_store.sqlite`)

Mode `0600`, WAL. Archived media is stored in `<data_dir>/plugins/rss/media/`; rolling media in `<rolling_cache_root>/rss/`.

```sql
CREATE TABLE IF NOT EXISTS subscriptions (
    feed_url TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    site_url TEXT,
    category TEXT,
    last_fetched_ts INTEGER,
    etag TEXT,
    last_modified TEXT
);

CREATE TABLE IF NOT EXISTS feeds (
    url TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    site_url TEXT,
    description TEXT,
    icon_url TEXT,
    last_fetched_ts INTEGER,
    is_archived INTEGER NOT NULL DEFAULT 0,
    is_full_media INTEGER NOT NULL DEFAULT 0,
    etag TEXT,
    last_modified TEXT
);
CREATE INDEX IF NOT EXISTS idx_feeds_archived_ts
    ON feeds (is_archived, last_fetched_ts DESC);

CREATE TABLE IF NOT EXISTS entries (
    feed_url TEXT NOT NULL,
    entry_id TEXT NOT NULL,
    title TEXT NOT NULL,
    author TEXT,
    link TEXT,
    published_ts INTEGER,
    summary TEXT NOT NULL DEFAULT '',
    content_text TEXT NOT NULL DEFAULT '',
    media_url TEXT,
    is_read INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (feed_url, entry_id)
);
CREATE INDEX IF NOT EXISTS idx_entries_feed_pub
    ON entries (feed_url, published_ts DESC);
CREATE INDEX IF NOT EXISTS idx_entries_pub
    ON entries (published_ts DESC);
```

---

## 4. Behavioral Features & CLI Subcommands

- **Read/Unread Tracking:** Opening an `Article` (`Enter` / `o`) marks `entries.is_read = 1` (unless the tab is a `PrivateTab`, which keeps read state in RAM only) and updates the tab's unread `primary_count` badge.
- **Article Reader & Inline Media:** Strips unsafe scripts/styles, renders structured `RichTextSpan` paragraphs and inline images, supports inline media expand/collapse (`e`, `Alt+e`, `E`, tile click), `Fit ↔ 1:1` zoom (`z` on static images), `.gif` / `format=gif` animated GIF classification, and offers "Open Original in External Browser" (`w`).
- **CLI Subcommands (`scry rss ...`):** `import-opml <PATH>`, `export-opml <PATH>`, `download <FEED_URL>`, `subscriptions`, and `screenshot <FEED_URL> [--width N]`.
