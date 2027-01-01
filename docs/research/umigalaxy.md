# Research: Supporting `umigalaxy.com` (Umi Galaxy Lite SSR) in `scry-plugin-chan`

## 1. Primary Sources Consulted

All protocol, routing, HTML DOM, media CDN, caching, and anti-bot claims in this document are traced directly to live unauthenticated public HTTP `GET` responses from `https://umigalaxy.com` and `https://media.umigalaxy.com` (observed 2027-01-01) and cross-referenced against the `scry` workspace:

- **Live Public Pages & Assets (`https://umigalaxy.com` — Umi Galaxy Lite SSR)**:
  - Home & Boards Directory: `GET https://umigalaxy.com/`, `GET https://umigalaxy.com/explore`
  - Board Index & Pagination: `GET https://umigalaxy.com/explore/technology`, `GET https://umigalaxy.com/explore/technology?page=2`, `GET https://umigalaxy.com/explore/overboard`
  - Catalog & Overboard Catalog: `GET https://umigalaxy.com/explore/technology/catalog`, `GET https://umigalaxy.com/explore/overboard/catalog`
  - Archive & Soft-404 Probes: `GET https://umigalaxy.com/explore/technology/archive`, `GET https://umigalaxy.com/explore/general/archive`, `GET https://umigalaxy.com/explore/technology/999999999`
  - Board Codex: `GET https://umigalaxy.com/explore/technology/codex`
  - Live Threads across 7 Boards (9 threads, 816 parsed posts, 301 attachments):
    - `/technology/`: `/explore/technology/1529` (144 posts), `/explore/technology/3721/av1g-av1-general` (8 posts)
    - `/general/`: `/explore/general/1442/global-thread` (429 posts), `/explore/general/3351` (14 posts, YouTube embed)
    - `/anime-manga/`: `/explore/anime-manga/133/classic-anime` (26 posts)
    - `/meta/`: `/explore/meta/266/feedback-and-suggestions` (132 posts, pinned + admin capcodes)
    - `/videogames/`: `/explore/videogames/3236/the-game-awards-2026` (25 posts)
    - `/television/`: `/explore/television/621/webm-thread` (25 posts, `.mp4`/`.webm` video attachments)
    - `/ai/`: `/explore/ai/2445/huge-leap-in-avif-encoding` (13 posts, cross-board media paths)
  - Public Stylesheet: `GET https://umigalaxy.com/_next/static/chunks/20x88cnb4tvpj.css?dpl=118add12` (full `.lp-*` selector inventory)
  - Media CDN Headers: `HEAD https://media.umigalaxy.com/technology/60da0b0ae7b38ac1/1798773153148s.webp`, `HEAD https://media.umigalaxy.com/television/1780111292253.mp4`
- **Workspace Codebase (`scry` & `scry-plugin-chan`)**:
  - [`Cargo.toml`](../../Cargo.toml), [`crates/scry-plugin-chan/Cargo.toml`](../../crates/scry-plugin-chan/Cargo.toml), [`verified_io.rs`](../../crates/scry-plugin-sdk/src/verified_io.rs)
  - [`endpoint.rs`](../../crates/scry-plugin-chan/src/model/api/endpoint.rs), [`post.rs`](../../crates/scry-plugin-chan/src/model/api/post.rs), [`board.rs`](../../crates/scry-plugin-chan/src/model/api/board.rs), [`catalog.rs`](../../crates/scry-plugin-chan/src/model/api/catalog.rs), [`index.rs`](../../crates/scry-plugin-chan/src/model/api/index.rs), [`mod.rs`](../../crates/scry-plugin-chan/src/model/api/mod.rs), [`client.rs`](../../crates/scry-plugin-chan/src/model/api/client.rs), [`archive_store.rs`](../../crates/scry-plugin-chan/src/model/archive_store.rs), [`repository.rs`](../../crates/scry-plugin-chan/src/model/repository.rs), [`tab.rs`](../../crates/scry-plugin-chan/src/model/tab.rs), [`draft.rs`](../../crates/scry-plugin-chan/src/model/draft.rs)

---

## 2. Engine & Origin Topology

`umigalaxy.com` runs a **Next.js App Router** application (`x-powered-by: Next.js`, `x-nextjs-postponed: 1` Partial Prerendering / React Suspense streaming) behind **Caddy** (`via: 1.1 Caddy`) and **Cloudflare** (`server: cloudflare`, HTTP/3).

Every public request to `https://umigalaxy.com/...` is transparently rewritten by Next.js middleware (`x-middleware-rewrite: /lite...`) to **Umi Galaxy Lite** — a server-rendered, 4chan-inspired HTML interface whose footer notes: *"Umi Galaxy Lite: the same site as the full one, in a simple layout"* (linking to `https://slop.umigalaxy.com` as *"Full site"*). Unlike 4chan and `8chan.moe`, **there is no public JSON read API documented or used on `umigalaxy.com`**; all browsing is driven by parsing the Lite SSR HTML.

| Responsibility | 4chan (`ChanDialect::FourChan`) | `8chan.moe` (`ChanDialect::LynxChan`) | `umigalaxy.com` (`ChanDialect::UmiGalaxy`) |
| :--- | :--- | :--- | :--- |
| **HTML / Read Surface** | `https://a.4cdn.org/*.json` | `https://8chan.moe/*.json` | `https://umigalaxy.com/explore/...` (Lite SSR HTML via `x-middleware-rewrite: /lite...`) |
| **Uploaded Media & Thumbnails** | `https://i.4cdn.org/{board}/{tim}{ext}` | `https://8chan.moe/.media/{sha256}.{ext}` | `https://media.umigalaxy.com/{board}[/{16hex}]/{tim}.{ext}` & `...s.webp` |
| **Static Assets / X Embeds** | `https://s.4cdn.org/...` | `https://8chan.moe/.static/...` | `https://umigalaxy.com/_next/...`, `/api/x-thumb/{tweet_id}`, `https://img.youtube.com/vi/{id}/mqdefault.jpg` |
| **Full SPA Origin (CSP)** | — | — | `https://slop.umigalaxy.com`, `https://api.umigalaxy.com` (not needed for read-only Lite) |
| **Primary Cookie Domain** | `4chan.org` | `8chan.moe` | `umigalaxy.com` (aliases `media.umigalaxy.com`, `slop.umigalaxy.com`) |
| **Read Scope in `scry`** | Read + Write + Archive | Read + Write + Archive | **Read-only browsing + full local `ArchiveStore` archiving** (Cloudflare Turnstile `challenges.cloudflare.com` present in CSP for posting) |

---

## 3. URL Routing, Board Slugs & Soft-404 Semantics

### 3.1 Board Directory (`/explore`) & Hyphenated Board Slugs
`GET https://umigalaxy.com/explore` (and `<nav class="lp-boardlist">` on every page) lists **8 boards** (7 topical boards + `overboard`). Each `.lp-boardrow` entry has the structure:
```html
<div class="lp-boardrow">
  <a href="/explore/anime-manga/catalog">/<!-- -->anime-manga<!-- -->/ - <!-- -->Anime &amp; Manga</a>
  <div class="lp-muted">Discussion centered around Japanese animation and comics.</div>
</div>
```

Observed board inventory (all boards currently work-safe / SFW, no NSFW badge or icon flags present in `/explore`):

| Board Slug | Display Name | Description (`lp-muted`) |
| :--- | :--- | :--- |
| `overboard` | Overboard | Threads from every board in one list. |
| `general` | General | General discussions |
| `anime-manga` | Anime & Manga | Discussion centered around Japanese animation and comics. |
| `ai` | Artificial Intelligence | For AI related discussions |
| `meta` | Meta | For discussions about the website |
| `television` | Movies & TV Shows | For your favorite movies and TV shows. |
| `technology` | Technology | For technology, for AI discussion check out the AI board |
| `videogames` | Videogames | From retro consoles to modern PC gaming. |

- **Critical `scry-plugin-chan` gap (`BoardCode::parse` in [`endpoint.rs:180-200`](../../crates/scry-plugin-chan/src/model/api/endpoint.rs#L180-L200))**:
  - `BoardCode::parse` currently restricts characters to `c.is_ascii_alphanumeric() || c == '_'` — **rejecting hyphens (`-`)**!
  - `anime-manga` (and any future hyphenated Umi Galaxy board) **fails `BoardCode::parse`**.
  - **Required fix**: Allow `-` inside `BoardCode::parse` (e.g. `c.is_ascii_alphanumeric() || matches!(c, '_' | '-')`, disallowing leading/trailing `-` and `".."`). Note that `parse_quote_href_target` in [`post.rs:2166`](../../crates/scry-plugin-chan/src/model/api/post.rs#L2166) and `encode_cross_thread_child_key` (via FNV-1a fallback for `len > 5` or non-alphanumeric chars) already tolerate hyphens.

### 3.2 Complete Endpoint & Route Table

| Resource | Umi Galaxy Lite URL | Observed Behavior |
| :--- | :--- | :--- |
| **Boards Directory** | `GET /explore` (or `/`) | `<div class="lp-boardrow">` entries + `<nav class="lp-boardlist">` |
| **Board Index (p1)** | `GET /explore/{board}` | 10 `.lp-thread` entries per page (`id="t{no}"`) + `.lp-pages` pagination |
| **Board Index (p2+)** | `GET /explore/{board}?page={n}` | Query-parameter pagination (`?page=2`, `?page=3`, …; 10 threads/page) |
| **Overboard Index** | `GET /explore/overboard` & `?page={n}` | 10 `.lp-thread` entries/page; each OP `.lp-info` includes `<a class="lp-pboard" href="/explore/{board}/catalog">/{board}/</a>` |
| **Board Catalog** | `GET /explore/{board}/catalog` | Flat `.lp-catalog` grid of `.lp-cthread` tiles (observed: 71 on `technology`). Supports `?sort=newest\|replies\|trending` (default: Last reply) |
| **Overboard Catalog** | `GET /explore/overboard/catalog` | Flat `.lp-catalog` grid (observed: 100 tiles); each tile includes `<a class="lp-cboard" href="/explore/{board}/catalog">/{board}/</a>` |
| **Thread** | `GET /explore/{board}/{thread_no}[/{slug}][#p{post}\|#q{post}]` | Full thread HTML; slug is optional (`/explore/technology/1529` and `/explore/technology/3721/av1g-av1-general` both return 200) |
| **Board Archive** | `GET /explore/{board}/archive` | **Does NOT exist** — returns **HTTP 200 soft-404** (`NEXT_HTTP_ERROR_FALLBACK;404`, `<meta name="robots" content="noindex"/>`) |
| **Board Codex** | `GET /explore/{board}/codex` | Wiki/guide page for the board (linked from `.lp-links` on board index) |

### 3.3 URL & Quote-Href Parser Gaps
1. **`SiteRegistry::parse_target_url_with_post` ([`endpoint.rs:1206-1460`](../../crates/scry-plugin-chan/src/model/api/endpoint.rs#L1206-L1460))**:
   - Currently strips `?query` *before* segment matching (`path.split(['#', '?']).next()` at L1255). For `ChanDialect::UmiGalaxy`, `?page={n}` on `/explore/{board}?page=2` must be extracted to populate `SiteParsedTarget::Board { page }`.
   - Must match the `/explore/` prefix (and `umigalaxy.com` / `www.umigalaxy.com` / `slop.umigalaxy.com` hosts):
     - `[]` or `["explore"]` -> `BoardTarget` for `Overboard(OverboardKind::All)` (matching `LynxChan`'s bare-host behavior at L1263).
     - `["explore", board_or_overboard]` -> `SiteParsedTarget::Board { page }` (honoring `?page=N`).
     - `["explore", board_or_overboard, "catalog"]` -> `SiteParsedTarget::Catalog`.
     - `["explore", board, thread_no_str, ..]` (where `thread_no_str` parses as `u64`) -> `SiteParsedTarget::Thread` (ignoring optional slug segment).
   - `BoardSpec::parse_for_dialect` ([`endpoint.rs:281-294`](../../crates/scry-plugin-chan/src/model/api/endpoint.rs#L281-L294)) currently recognizes `"overboard"` only when `dialect == ChanDialect::LynxChan`; must also recognize `"overboard"` when `dialect == ChanDialect::UmiGalaxy`.
2. **`parse_quote_href_target` ([`post.rs:2123-2198`](../../crates/scry-plugin-chan/src/model/api/post.rs#L2123-L2198))**:
   - Currently matches only `[board_raw, "thread" | "res" | "last", thread_str, ..]`.
   - Umi Galaxy cross-thread/cross-board quote anchors (`class="lp-ql lp-ql-x"`) use `href="/explore/{board}/{thread_no}[/{slug}]#p{post_no}"`, e.g.:
     ```html
     <a href="/explore/technology/1560/guns-blades-armaments#p3498" class="lp-ql lp-ql-x" data-q="3498">&gt;&gt;3498 &#8594;</a>
     ```
   - Adding a match arm `["explore", board_raw, thread_str, ..]` (when `thread_str` parses as `u64 > 0`) enables 1-step cross-thread and cross-board inline quote resolution with zero archive/index guesswork.

---

## 4. Next.js Streaming SSR Architecture & HTML DOM Parsing Contract

### 4.1 Critical Finding: React Suspense Streaming `<div hidden id="S:...">` Chunks
Because `umigalaxy.com` uses Next.js Partial Prerendering (`x-nextjs-postponed: 1`), the initial HTML shell contains empty `<template id="B:1"></template>` placeholders, while the **actual server-rendered HTML** is streamed at the end of `<body>` inside `<div hidden id="S:...">` containers (paired with `<script>$RS("S:...", "P:...")</script>` swap instructions):

1. **All DOM nodes are present in raw HTTP HTML** (no headless browser or JS execution is needed; `scraper::Html::parse_document` parses them directly and ignores `<script>` bodies containing React RSC Flight strings).
2. **Posts are split across multiple `S:` divs — NOT always nested inside `.lp-thread`!**
   - **Thread pages** (e.g. `/explore/general/1442/global-thread`, 429 posts): The OP and initial replies live inside `<div hidden id="S:1"><div class="lp-thread">...`, while subsequent replies stream as top-level `<div hidden id="S:d"><div class="lp-postc lp-replyc" id="pc1449">...` **outside** `.lp-thread`.
   - **Board index pages** (e.g. `/explore/technology`, 10 threads / 49 posts): `S:1` holds all 10 `<div class="lp-thread" id="t{no}">` containers (28 posts), while the remaining 21 preview replies stream in individual `<div hidden id="S:4">`, `<div hidden id="S:7">`, … containers **outside** `.lp-thread`!
   - **Verified invariant across all 12 sampled pages (9 threads + 3 board indexes, 979 posts total)**:
     - Every `.lp-post` (`lp-op` or `lp-reply`) appears **exactly once** in document order (0 duplicates; thread post IDs strictly ascending).
     - **100% of `.lp-post` elements (979 / 979)** contain `<button ... class="lp-pmbtn" data-pm="{post_no}" data-t="{thread_no}" data-b="{board_slug}" [data-op="1"]>`.
     - Therefore:
       - On **Thread pages**: select all `.lp-post` at document level (excluding any inside `<template>`).
       - On **Board Index pages**: first collect the ordered `.lp-thread` shells (`id="t{thread_no}"`, plus `.lp-omitted` counts inside each `.lp-thread`), then attach every document-level `.lp-post` to its owning thread via `.lp-pmbtn[data-t]` (falling back to `.lp-no a[href]` if needed)! This guarantees zero lost preview replies regardless of React Suspense chunk boundaries.

### 4.2 Soft-404 Detection (`HTTP 200` + `NEXT_HTTP_ERROR_FALLBACK;404`)
Probing both `GET /explore/technology/archive` and `GET /explore/technology/999999999` returned:
- Status: **`HTTP/3 200`** (with `x-nextjs-postponed: 1`)
- Body: `<meta name="robots" content="noindex"/>` and `<script>...$RX("B:1","NEXT_HTTP_ERROR_FALLBACK;404")</script>`, with **no `S:1` div** and **no `.lp-post` / `.lp-thread` / `.lp-cthread`**.
- **Impact on `ChanClient` ([`client.rs`](../../crates/scry-plugin-chan/src/model/api/client.rs))**:
  - For `ChanDialect::UmiGalaxy`, `fetch_text_with_headers` (or `parse_site_*`) **must** detect `body.contains("NEXT_HTTP_ERROR_FALLBACK;404")` and map it to `TransportOutcome::NotFound` / `ApiError::NotFound`, rather than surfacing a parse error.

---

## 5. HTML-to-Model Field Mapping (`Thread`, `IndexPage`, `CatalogThread`, `Post`)

### 5.1 Post Header & Metadata (`.lp-post`, `.lp-info`)
Observed OP and reply HTML:
```html
<div class="lp-post lp-op" id="p1442">
  <div class="lp-file" data-gallery-post="1442" ...>...</div>
  <div class="lp-info">
    <a class="lp-pboard" href="/explore/general/catalog">/<!-- -->general<!-- -->/</a> <!-- overboard index only -->
    <span class="lp-subject">Global Thread</span>
    <span class="lp-name"><a href="/profile/void">void</a></span>
    <span class="lp-cap-admin"> ## Admin</span>
    <span class="lp-tag"> <!-- -->[<a href="/community/clans/founders-clan" title="Clan: Founders clan">CFND</a>]</span>
    <span class="lp-tag"> <!-- -->[<a href="/community/alliances/founders-alliance" title="Alliance: Founders Alliance">AFND</a>]</span>
    <time class="lp-date" dateTime="2026-08-23T18:17:54.232Z">08/23/26(Sun)18:17:54</time>
    <span class="lp-no">
      <a href="/explore/general/1442/global-thread#p1442" title="Link to this post">No.</a>
      <a href="/explore/general/1442/global-thread#q1442" class="lp-qno" data-q="1442" title="Reply to this post">1442</a>
    </span>
    <span class="lp-sticky" title="Pinned to the top of the board"><svg .../></span> <!-- when pinned -->
    <span class="lp-bracket lp-replylink"><a href="/explore/...">Reply</a></span> <!-- board index only -->
    <button type="button" class="lp-pmbtn" data-pm="1442" data-t="1442" data-b="general" data-op="1"></button>
    <span class="lp-backlinks"><a href="...#p3543" class="lp-ql" data-q="3543">&gt;&gt;3543</a></span>
  </div>
  <blockquote class="lp-msg">...</blockquote>
</div>
```

| Concept | Umi Galaxy Lite DOM Selector / Attribute | `scry-plugin-chan` `Post` Field Mapping |
| :--- | :--- | :--- |
| **Post Number** | `.lp-post[id="p{no}"]` or `.lp-pmbtn[data-pm]` | `no: u64` |
| **Parent Thread** | `.lp-pmbtn[data-t]` (and `lp-op` / `data-op="1"`) | `resto: 0` on OP, `resto: thread_no` on replies |
| **Origin Board** | `.lp-pmbtn[data-b]` (or `.lp-pboard` on overboard) | `origin_board: Option<String>` (essential for `/overboard`) |
| **Timestamp** | `time.lp-date[dateTime]` (RFC 3339 ISO-8601 UTC, e.g. `"2027-01-01T03:12:35.377Z"`) + inner text `"01/01/27(Fri)03:12:35"` | Parse `dateTime` via `chrono::DateTime::parse_from_rfc3339` -> `time: u64`; inner text -> `now: Option<String>` |
| **Subject** | `.lp-info .lp-subject` | `sub: Option<String>` |
| **Author** | `.lp-info .lp-name` (`Anonymous` or `<a href="/profile/{u}">{u}</a>`) | `name: String` (Note: clan/alliance `.lp-tag` text like `[CFND] [AFND]` can optionally append to `trip` or `name` — see Section 9 open questions) |
| **Capcode** | `.lp-cap-admin` (`" ## Admin"`), `.lp-cap-mod` (confirmed in `lite.css`) | `capcode: Some("admin")` / `Some("mod")` (matches [`format_capcode_label`](../../crates/scry-plugin-chan/src/model/api/post.rs#L1740)) |
| **Poster ID** | `.lp-pid` (present in `lite.css`, not enabled on sampled boards) | `id: Option<String>` if `.lp-pid` is present |
| **Sticky / Pinned** | `.lp-info .lp-sticky` (`title="Pinned to the top of the board"`) | `sticky: Some(1)` |
| **Locked / Archived** | No `.lp-locked`/`.lp-archived` selector observed in `lite.css` (`.lp-mclosed` exists for media/polls); thread header `.lp-links` shows `<span class="lp-muted">{R} replies, {I} images</span>` | `closed: None`, `archived: None` unless a locked/closed badge appears |
| **Omitted Counts** | `.lp-omitted`: `"{N} replies and {M} images not shown."` or `"{N} reply not shown."` (note React `<!-- -->` comment nodes between tokens) | `omitted_posts: Some(N)`, `omitted_images: Some(M)` on OP in `IndexPage` |
| **Pagination** | `.lp-pages` (`<span class="lp-current lp-bracket">1</span><span class="lp-bracket"><a href="/explore/technology?page=2">2</a></span>...`) | Max page number parsed from `.lp-pages` (10 threads/page) |
| **Backlinks** | `.lp-backlinks` | Ignored on parse (`ThreadIndexCache` computes backlinks dynamically from `com`) |

### 5.2 Catalog Tiles (`.lp-catalog` -> `.lp-cthread`)
Observed tile HTML (single-board and overboard):
```html
<div class="lp-cthread">
  <a class="lp-cthumb" href="/explore/technology/3721/av1g-av1-general"
     data-hover="https://media.umigalaxy.com/technology/60da0b0ae7b38ac1/1798773153148.webp"
     data-hover-w="600" data-hover-h="323">
    <img src="https://media.umigalaxy.com/technology/60da0b0ae7b38ac1/1798773153148s.webp"
         alt="/av1g/ - AV1 General" width="150" height="81" .../>
  </a>
  <a class="lp-cboard" href="/explore/technology/catalog">/<!-- -->technology<!-- -->/</a> <!-- overboard only -->
  <div class="lp-cmeta">R: <b>7</b> / I: <b>6</b></div>
  <div class="lp-cmore">
    <b class="lp-subject">/av1g/ - AV1 General<!-- -->: </b>...truncated teaser...
    <template>
      <div class="lp-subject">/av1g/ - AV1 General</div>
      <blockquote class="lp-msg">...FULL OP HTML...</blockquote>
    </template>
  </div>
</div>
```
Key catalog subtleties:
1. **No timestamp in catalog tiles**: `.lp-cthread` does **not** carry a `dateTime` attribute. Sort order is server-defined (default: Last reply / bump order). `CatalogThread.time` can be synthesized from the millisecond upload timestamp in the media filename (`1798773153148` / 1000) when available, or `0` with `time_is_bump_fallback = true` (already supported on [`CatalogThread`](../../crates/scry-plugin-chan/src/model/api/catalog.rs#L94)).
2. **Full OP HTML inside `<template>`**: `.lp-cmore > template > blockquote.lp-msg` contains the **untruncated** OP comment HTML! Note that `scraper` parses `<template>` contents into a document fragment (`Element::attr` / inner HTML) — extracting from `<template>` avoids truncated `…` teasers, with fallback to `.lp-cmore` direct text if `<template>` is absent.
3. **No-file & Embed catalog tiles**:
   - Text-only threads render `<a class="lp-cthumb" href="..."><span class="lp-nofile">No file</span></a>` (no `<img>`).
   - YouTube embed threads render `<a class="lp-cthumb lp-embed-thumb" href="..."><img src="https://img.youtube.com/vi/{id}/mqdefault.jpg" .../><span class="lp-embed-play" aria-hidden="true"></span></a>`.
4. **Overboard `origin_board`**: On `/explore/overboard/catalog`, `.lp-cboard` (and the `/explore/{board}/{no}` `href` on `.lp-cthumb`) gives the exact `origin_board` for each tile, plugging directly into [`CatalogThread::origin_board`](../../crates/scry-plugin-chan/src/model/api/catalog.rs#L84) and [`CatalogThread::stream_item_key`](../../crates/scry-plugin-chan/src/model/api/catalog.rs#L207).

---

## 6. Media, Attachments & Embeds (`media.umigalaxy.com`)

### 6.1 Single-Attachment Model & Dual CDN URL Shapes
Across all 816 parsed posts in 9 live threads, **every post has either `0` (515 posts) or `1` (301 posts) `.lp-file` block** (`0` multi-file posts observed).

Observed `.lp-file` HTML variants:
- **Standard Image (`.webp`, `.gif`)**:
  ```html
  <div class="lp-file" data-gallery-post="3721"
       data-gallery-full="https://media.umigalaxy.com/technology/60da0b0ae7b38ac1/1798773153148.webp"
       data-gallery-thumb="https://media.umigalaxy.com/technology/60da0b0ae7b38ac1/1798773153148s.webp"
       data-gallery-name="av1.webp">
    <div class="lp-filetext">File:<!-- --> <a href="https://media.umigalaxy.com/technology/60da0b0ae7b38ac1/1798773153148.webp" ...>av1.webp</a> (104 KB, 600x323)</div>
    <a class="lp-thumb" href="..." data-hover="..." data-hover-w="600" data-hover-h="323">
      <img src="https://media.umigalaxy.com/technology/60da0b0ae7b38ac1/1798773153148s.webp" alt="av1.webp" width="250" height="135" .../>
    </a>
  </div>
  ```
- **Video (`.mp4`, `.webm`)**: adds boolean attribute `data-gallery-video=""` (and omits `data-gallery-thumb`, though `<a class="lp-thumb"><img src="...s.webp">` still provides the `.webp` video thumbnail!).
- **Spoilered File**: adds `data-gallery-spoiler=""` and replaces `<img>` with `<span class="lp-spoiler-thumb">Spoiler</span>` (no thumbnail `<img>` emitted!).
- **External Embeds (YouTube / X)**:
  - YouTube: `.lp-filetext` reads `Embed: YouTube video`; `<a class="lp-thumb lp-embed-thumb" href="https://www.youtube.com/watch?v=..."><img src="https://img.youtube.com/vi/{id}/mqdefault.jpg" .../><span class="lp-embed-play" aria-hidden="true"></span></a>`.
  - X / Twitter: `<a class="lp-thumb lp-embed-thumb" href="https://x.com/{user}/status/{id}..." title="Show X post"><img src="/api/x-thumb/{id}" class="lp-xthumb" .../><span class="lp-embed-x" aria-hidden="true">X</span></a>`.

**Critical Media URL Anatomy Findings**:
1. **Two URL path formats coexist on `media.umigalaxy.com`**:
   - Legacy (pre-late-2026): `https://media.umigalaxy.com/{board}/{tim}.{ext}` + `{tim}s.webp` (e.g. `/general/1787509071841.webp`)
   - Current: `https://media.umigalaxy.com/{board}/{16-hex-hash}/{tim}.{ext}` + `{tim}s.webp` (e.g. `/technology/60da0b0ae7b38ac1/1798773153148.webp`)
2. **Moved threads keep their original board in the media path**: On `/technology/` threads `#468`, `#275`, and `/ai/` thread `#2445`, media URLs point to `https://media.umigalaxy.com/general/...` or `/technology/...`.
3. **Conclusion**: `ChanSite` **must NEVER reconstruct Umi Galaxy media URLs from `(board, tim, ext)`**. Instead, populate `PostAttachment.remote_url` and `PostAttachment.remote_thumb_url` (and `CatalogThread.thumb_url_override` / `image_url_override`) verbatim from the HTML attributes (`data-gallery-full`, `data-gallery-thumb` / `img[src]`). Both [`Post::image_url` / `Post::thumbnail_url`](../../crates/scry-plugin-chan/src/model/api/post.rs#L1451-L1480) and [`CatalogThread::thumbnail_url`](../../crates/scry-plugin-chan/src/model/api/catalog.rs#L155-L170) already support exact URL overrides!
4. **CDN Headers**: `media.umigalaxy.com` serves `cache-control: public, max-age=31536000, immutable`, `etag`, `last-modified`, and `content-type: image/webp` / `video/mp4`.

### 6.2 Image Format & Decoding Verification (`webp` vs `avif`)
- **Observed extensions across 301 attachments**:
  - Full media: `.webp` (majority), `.mp4`, `.gif`, `.webm`. **Zero `.avif`, `.jpg`, or `.png` attachments were observed** (even in `/ai/2445/huge-leap-in-avif-encoding`, every uploaded image is served as `.webp`).
  - Thumbnails: **100% `.webp`** (`{tim}s.webp`, 878/878 observed).
- **Workspace support check**:
  - [`Cargo.toml:73`](../../Cargo.toml#L73) & [`crates/scry-plugin-chan/Cargo.toml:26`](../../crates/scry-plugin-chan/Cargo.toml#L26): `image = { version = "0.25", default-features = false, features = ["gif", "png", "jpeg", "webp"] }` — **`.webp` decoding is ALREADY enabled** (as is `egui_extras`'s `"webp"` feature at [`Cargo.toml:45`](../../Cargo.toml#L45)).
  - **`.avif` is NOT enabled** in `image` (nor in `egui_extras`). Additionally, [`sniff_media_format`](../../crates/scry-plugin-sdk/src/verified_io.rs#L412-L441) matches ISO-BMFF `ftyp` boxes (`&bytes[4..8] == b"ftyp"`) indiscriminately as `SniffedMediaFormat::Mp4` without inspecting major brands (`avif`/`avis`). If Umi Galaxy ever serves raw `.avif` in the future, `image` would need the `avif` feature (or `dav1d`/pure-Rust decoder) and `sniff_media_format` would need `ftypavif` disambiguation — not required today since `media.umigalaxy.com` transcodes/serves images as `.webp`.
- **Disk archiving**: `ArchiveStore::write_sniffed_thumbnail` ([`archive_store.rs:730`](../../crates/scry-plugin-chan/src/model/archive_store.rs#L730)) already sniffs `.webp` via `sniff_media_extension` and writes `thumbnails/{stem}.webp`, and `PostAttachment.file_id` can use the numeric `{tim}` (e.g. `1798773153148`) so `{tim}{ext}` and `thumbnails/{tim}s.webp` work seamlessly with `ArchiveNamingConfig`.

---

## 7. Comment Markup (`.lp-msg`) & Parser Quirks

Observed HTML tags and CSS classes inside `<blockquote class="lp-msg">` across 816 posts:

| Feature | Emitted HTML in `.lp-msg` | Handling in `scry-plugin-chan` |
| :--- | :--- | :--- |
| **Line breaks** | `<br>` and `<br />` | Already converted to `\n` by [`clean_html_comment`](../../crates/scry-plugin-chan/src/model/api/post.rs#L2709-L2732) |
| **Greentext** | `<span class="text-green-400">&gt;...</span>` | Leading `>` survives tag stripping -> rendered as greentext automatically |
| **Local Quote** | `<a href="#p2445" class="lp-ql" data-q="2445">&gt;&gt;2445 (OP)</a>` or `&gt;&gt;2574` | `extract_reply_quotes` parses `&gt;&gt;2445`; strip server-baked ` (OP)` before storing in `com` so `annotate_quote_references` doesn't double-append `(OP)` |
| **Cross-Thread / Cross-Board Quote** | `<a href="/explore/technology/1560/guns-blades-armaments#p3498" class="lp-ql lp-ql-x" data-q="3498">&gt;&gt;3498 &#8594;</a>` | Add `["explore", board, thread_no, ..]` to [`parse_quote_href_target`](../../crates/scry-plugin-chan/src/model/api/post.rs#L2123-L2198) |
| **Dead / Deleted Quote** | `<span class="lp-ql-dead"><s>&gt;&gt;2052</s> (deleted)</span>` | **CRITICAL QUIRK** — see below! |
| **Spoiler** | `<span class="spoiler">hidden text</span>` | Already rewritten to `[spoiler]...[/spoiler]` by `sanitize_markup_for_lynxchan` (triggered when `raw.contains("class=\"spoiler\"")` at [`post.rs:2715`](../../crates/scry-plugin-chan/src/model/api/post.rs#L2715)) |
| **Strikethrough** | `<s>struck text</s>` | **CRITICAL QUIRK** — see below! |
| **Code / Pre** | `<pre><code>...</code></pre>` and inline `<code>...</code>` | `<pre>` already wrapped in `[code]...[/code]` by `rewrite_4chan_spoiler_and_code_tags` |
| **Bold / Italic / Headings / Lists** | `<strong>`, `<em>`, `<h1>`, `<h2>`, `<ul>`, `<li>` | Stripped to plain text (or `<li>` prefixed with `• ` / newline during normalization) |
| **External Links** | `<a href="https://..." class="ugc-external-link text-blue-400 underline" ...>https://...</a>` | Plain URL text survives stripping and is auto-linkified by `tokenize_comment_line` |
| **User Mentions** | `<a href="/profile/void" class="mention text-blue-400 hover:underline">@void</a>` | Preserves `@void` text |

### Critical Markup Quirk: `<s>` Collision with 4chan Spoilers
In [`crates/scry-plugin-chan/src/model/api/post.rs:2455-2459`](../../crates/scry-plugin-chan/src/model/api/post.rs#L2455-L2459), `rewrite_4chan_spoiler_and_code_tags` converts **every `<s>...</s>` tag** into `[spoiler]...[/spoiler]` (because 4chan uses `<s>` for spoilers).
- On Umi Galaxy, `<s>...</s>` is **strikethrough** (Markdown `~~strike~~`) AND is used inside dead quotes (`<span class="lp-ql-dead"><s>&gt;&gt;2052</s> (deleted)</span>`), whereas spoilers use `<span class="spoiler">`.
- **Required fix**: Normalize Umi Galaxy `.lp-msg` HTML in `umigalaxy.rs` before storing `Post.com`: unwrap `<span class="lp-ql-dead"><s>...</s>` to plain `>>2052 (deleted)` (or `~~...~~`) and rewrite remaining `<s>...</s>` to `~~...~~` so `clean_html_comment` never misclassifies strikethrough or dead quotes as spoilers.

---

## 8. HTTP Headers, Conditional Caching (`304`) & Anti-Bot Posture

Observed response headers on `GET https://umigalaxy.com/explore/technology/3721/av1g-av1-general`:
```http
HTTP/3 200
cache-control: public, s-maxage=1, stale-while-revalidate=59
content-type: text/html; charset=utf-8
last-modified: Fri, 01 Jan 2027 18:22:14 GMT
vary: rsc, next-router-state-tree, next-router-prefetch, next-router-segment-prefetch, Accept-Encoding
via: 1.1 Caddy
x-middleware-rewrite: /lite/explore/technology/3721/av1g-av1-general
x-nextjs-postponed: 1
x-nextjs-stale-time: 300
x-powered-by: Next.js
cf-cache-status: HIT
server: cloudflare
```

1. **Conditional `If-Modified-Since` -> `HTTP/3 304 Not Modified`**:
   - Verified live: sending `If-Modified-Since: Fri, 01 Jan 2027 18:22:14 GMT` back-to-back returned **`HTTP/3 304`** (`cf-cache-status: HIT`, `age: 2`) while within Cloudflare's `s-maxage=1, stale-while-revalidate=59` window.
   - No `ETag` header is emitted on HTML pages; `ArchiveStore::save_http_validator` / `load_http_validator` ([`archive_store.rs:743-760`](../../crates/scry-plugin-chan/src/model/archive_store.rs#L743-L760)) already persists exact `Last-Modified` strings per `(site_id, url)`.
2. **Anti-Bot / Cloudflare**:
   - Standard public `GET` requests with a normal User-Agent (`Mozilla/5.0`) succeeded with **zero challenges** across all 17 live requests.
   - Because Cloudflare sits in front of `umigalaxy.com` (and Turnstile `challenges.cloudflare.com` is in CSP), `ChanClient`'s existing Cloudflare 403/503 challenge detection (`TransportOutcome::CloudflareChallenge` -> browser cookie import banner) already covers any future edge challenge without bypassing anything.
3. **Rate Limits**:
   - `ChanPlugin`'s default `1,000 ms` API spacing (`DEFAULT_CHAN_API_MIN_INTERVAL_MS`) and `>= 10s` same-thread poll interval are polite and well within `s-maxage=1, stale-while-revalidate=59`.

---

## 9. Workspace Seams, Gaps & Design Decisions for `ChanDialect::UmiGalaxy`

Every concrete integration point across `crates/scry-plugin-chan` (and `Cargo.toml`):

| Subsystem / File | Concrete Seam / Gap | Required Change for `ChanDialect::UmiGalaxy` |
| :--- | :--- | :--- |
| **`crates/scry-plugin-chan/Cargo.toml`** | `scraper = "0.29"` is already in workspace [`Cargo.toml:67`](../../Cargo.toml#L67) but not yet wired into `scry-plugin-chan`. | Add `scraper.workspace = true` to `crates/scry-plugin-chan/Cargo.toml` (zero new crates in `Cargo.lock`). |
| **`endpoint.rs`** | 1. `ChanDialect` has `FourChan`, `LynxChan`.<br>2. `BoardCode::parse` ([L180](../../crates/scry-plugin-chan/src/model/api/endpoint.rs#L180)) rejects `-` (`anime-manga`).<br>3. `BoardSpec::parse_for_dialect` ([L286](../../crates/scry-plugin-chan/src/model/api/endpoint.rs#L286)) gates `overboard` to `LynxChan`.<br>4. URL builders (`boards_url`, `catalog_url`, `index_page_url`, `thread_url`, `canonical_*_uri`) assume `/{board}/...json`.<br>5. `parse_target_url_with_post` strips `?page=2` before matching and doesn't match `/explore/...`. | Add `UMI_GALAXY_SITE_ID = "umigalaxy"`, `ChanDialect::UmiGalaxy`, `ChanSite::umi_galaxy()` (`api_base`/`static_base`/`sys_base` = `https://umigalaxy.com`, `image_base` = `https://media.umigalaxy.com`), register in `default_builtin_sites()` / `SiteRegistry::normalize()`, allow `-` in `BoardCode`, allow `overboard` for `UmiGalaxy`, and add `/explore/...` URL builders + `?page=N` parsing. |
| **`tab.rs`** | `effective_site_id` ([L44](../../crates/scry-plugin-chan/src/model/tab.rs#L44)) and `builtin_or_shorthand_site_for_route` ([L90](../../crates/scry-plugin-chan/src/model/tab.rs#L90)) hardcode `"4chan"` and `"8chan.moe"` shorthands. | Add `"umigalaxy" \| "umigalaxy.com" \| "slop.umigalaxy.com"` shorthand resolution -> `SiteId::umi_galaxy()`. |
| **`api/umigalaxy.rs` + `api/mod.rs`** | `parse_site_boards`, `parse_site_catalog`, `parse_site_index_page`, `parse_site_thread` ([`mod.rs:282-328`](../../crates/scry-plugin-chan/src/model/api/mod.rs#L282-L328)) match `ChanDialect`. | Add `pub(crate) mod umigalaxy;` implementing `scraper`-based parsers for `/explore`, `/explore/{b}[?page=N]`, `/explore/{b}/catalog`, and `/explore/{b}/{no}`, handling Suspense `S:` chunks via `.lp-pmbtn[data-t]`, soft-404 `NEXT_HTTP_ERROR_FALLBACK;404`, and `<s>` strikethrough sanitization. |
| **`post.rs`** | `parse_quote_href_target` ([L2123](../../crates/scry-plugin-chan/src/model/api/post.rs#L2123)) doesn't recognize `/explore/{board}/{thread_no}[/{slug}]#p{post}`. | Add `["explore", board_raw, thread_str, ..]` arm. |
| **`client.rs`** | 1. Soft-404 (`HTTP 200` + `NEXT_HTTP_ERROR_FALLBACK;404`).<br>2. Board archive fetch (`fetch_archive` / FoolFuuka fallback at L2094, L2170, L2543 already gated to `FourChan`!).<br>3. `fetch_boards` / `fetch_index_page` / `fetch_catalog` / `fetch_thread` dispatch. | Detect `NEXT_HTTP_ERROR_FALLBACK;404` on `UmiGalaxy` -> `TransportOutcome::NotFound`; return empty/unsupported archive list for `UmiGalaxy` (no remote archive route); keep FoolFuuka gated strictly to `FourChan`. |
| **`draft.rs` & `repository.rs`** | `SiteCapabilities::for_dialect` ([`draft.rs:48`](../../crates/scry-plugin-chan/src/model/draft.rs#L48)) and `fetch_captcha_prompt` ([`repository.rs:3718`](../../crates/scry-plugin-chan/src/model/repository.rs#L3718)) match `ChanDialect`. | Add `read_only: bool` (or `supports_posting: bool`) on `SiteCapabilities` (`false` for `UmiGalaxy`) so Quick Reply / Delete UI cleanly disables posting on read-only sites without attempting Turnstile or unsupported endpoints. |
| **`archive_store.rs` & `db.rs`** | Already site-partitioned (`{storage_dir}/{site_id}/{board}/{YYYY-MM}/{thread_no}/`, `site` column in SQLite `archive.db`, `write_sniffed_thumbnail` supports `.webp`, `PostAttachment.remote_url`/`remote_thumb_url` supported). | Works out of the box once `PostAttachment` carries `file_id = "{tim}"`, `ext = ".webp"|".mp4"|".webm"|".gif"`, and exact `remote_url` / `remote_thumb_url`! |
