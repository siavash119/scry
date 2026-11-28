# Research: Supporting `8chan.moe` (LynxChan + Aleph) in `bough-plugin-chan`

## 1. Primary Sources Consulted

All protocol, schema, markup, media, caching, and anti-bot claims in this document are traced directly to first-party upstream source code and documentation:

- **LynxChan Engine (`2.10` / `master`)** — [`https://gitgud.io/LynxChan/LynxChan`](https://gitgud.io/LynxChan/LynxChan) (commit `04eee34be0b0506a8cf748f6d0fb051fff183a82`):
  - [`doc/Json.txt`](https://gitgud.io/LynxChan/LynxChan/-/blob/04eee34be0b0506a8cf748f6d0fb051fff183a82/doc/Json.txt) — JSON endpoint schemas (`JSO_ID::01`–`06`).
  - [`doc/Form.txt`](https://gitgud.io/LynxChan/LynxChan/-/blob/04eee34be0b0506a8cf748f6d0fb051fff183a82/doc/Form.txt) — `/*.js` form/JSON API (`PAG_ID::01`–`101`).
  - [`doc/Paths.txt`](https://gitgud.io/LynxChan/LynxChan/-/blob/04eee34be0b0506a8cf748f6d0fb051fff183a82/doc/Paths.txt), [`doc/Model.txt`](https://gitgud.io/LynxChan/LynxChan/-/blob/04eee34be0b0506a8cf748f6d0fb051fff183a82/doc/Model.txt), [`doc/Markdown.txt`](https://gitgud.io/LynxChan/LynxChan/-/blob/04eee34be0b0506a8cf748f6d0fb051fff183a82/doc/Markdown.txt).
  - Backend implementation under [`src/be/engine/`](https://gitgud.io/LynxChan/LynxChan/-/tree/04eee34be0b0506a8cf748f6d0fb051fff183a82/src/be/engine) (`jsonBuilder.js`, `uploadHandler.js`, `postingOps/common.js`, `requestHandler.js`, `cacheHandler.js`, `gridFsHandler.js`, `bypassOps.js`, `captchaOps.js`) and [`src/be/form/`](https://gitgud.io/LynxChan/LynxChan/-/tree/04eee34be0b0506a8cf748f6d0fb051fff183a82/src/be/form) (`newThread.js`, `replyThread.js`, `contentActions.js`, `captcha.js`, `solveCaptcha.js`, `noCookieCaptcha.js`, `renewBypass.js`, `boards.js`, `archives.js`).
- **`8chan.moe` Official Frontend (`Aleph`)** — [`https://gitgud.io/8chan/Aleph`](https://gitgud.io/8chan/Aleph) (`dev` branch, commit `c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b`):
  - [`types/ThreadJson.ts`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/types/ThreadJson.ts), [`types/CatalogJson.ts`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/types/CatalogJson.ts).
  - [`static/js/api.js`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/static/js/api.js), [`static/js/thread.js`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/static/js/thread.js), [`static/js/board.js`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/static/js/board.js), [`static/js/catalog.js`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/static/js/catalog.js), [`static/js/posting.js`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/static/js/posting.js), [`static/js/postCommon.js`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/static/js/postCommon.js), [`static/js/quoting.js`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/static/js/quoting.js), [`static/js/thumbs.js`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/static/js/thumbs.js), [`static/js/captchaUtils.js`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/static/js/captchaUtils.js), [`static/js/bypassUtils.js`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/static/js/bypassUtils.js), [`static/js/validationWorker.js`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/static/js/validationWorker.js), [`static/js/autoUpdater.js`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/static/js/autoUpdater.js), [`static/js/favoriteBoards.js`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/static/js/favoriteBoards.js).
  - [`static/pages/posting.html`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/static/pages/posting.html), [`static/pages/about.html`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/static/pages/about.html), [`static/pages/links.html`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/static/pages/links.html), [`templates/content/header.html`](https://gitgud.io/8chan/Aleph/-/blob/c917b2952d1d9179e8fa8f9b1c2d8e8bd47abe7b/templates/content/header.html).
- **`8chan.moe` Backend Add-ons** —
  - [`https://gitgud.io/8chan/moe_modifications`](https://gitgud.io/8chan/moe_modifications) (commit `4f1e526b92db34830a76383f744eb56b18e77964`): `index.js`, `moe_markdown.js`, `sage_box.js`, `bumplock.js`, `video_thumbs.js`, `prevent_reflow.js`, `rotate_ids.js`, `latex.js`, `syntax_highlighting.js`, `truncate_posts.js`, `extend_templates.js`, `delete_permissions.js`.
  - [`https://gitgud.io/8chan/turpentine`](https://gitgud.io/8chan/turpentine) (commit `0a4c23d795a92d3413bc1ce9c361d7e68ca26189`): Varnish cache media `PURGE` integration (`purge.js`).
  - [`https://gitgud.io/8chan/webring`](https://gitgud.io/8chan/webring) (commit `6a5da2bf12cf021bcd514b78ccf561d19a154d50`): `/webring.json` and `/addon.js/webring` board directory endpoints (`index.js`).
- **Workspace Codebase (`bough` & `rschan`)** —
  - [endpoint.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/api/endpoint.rs), [post.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/api/post.rs), [board.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/api/board.rs), [catalog.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/api/catalog.rs), [index.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/api/index.rs), [client.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/api/client.rs), [posting.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/api/posting.rs), [archive_store.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/archive_store.rs), [db.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/db.rs), [repository.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/repository.rs), [tab.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/tab.rs), [session.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/session.rs), [draft.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/draft.rs), [settings.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/settings.rs), [cookie.rs](file:///home/arya/src/rschan/rschan/crates/bough-core/src/cookie.rs), and [ADR 0010](file:///home/arya/src/rschan/rschan/docs/adr/0010-deepen-shell-core-chan-repository-and-session-revisions.md).

---

## 2. Engine & Origin Topology

`8chan.moe` runs **LynxChan `2.10`** (`moe_modifications/index.js` L6) with the **Aleph** frontend (`Aleph/static/pages/links.html` L24–27) behind a two-tier **Varnish `7.5` / `7.7` (`bfcdn.host`)** edge cache integrated via `turpentine` (`turpentine/purge.js` L18–36).

Unlike 4chan's 5-host split (`boards.4chan.org` / `boards.4channel.org`, `a.4cdn.org`, `i.4cdn.org`, `s.4cdn.org`, `sys.4chan.org`), **every resource on `8chan.moe` is served from the single origin `https://8chan.moe`** (`LynxChan/doc/Paths.txt` L3–36):

| Responsibility | 4chan (`ChanSite::four_chan()` in [endpoint.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/api/endpoint.rs#L36-L44)) | `8chan.moe` (`LynxChan/doc/Paths.txt`) |
| :--- | :--- | :--- |
| **HTML Pages** | `https://boards.4chan.org/{board}/...` | `https://8chan.moe/{boardUri}/...` |
| **JSON Read API** | `https://a.4cdn.org/...` (`api_base`) | `https://8chan.moe/...` |
| **Uploaded Media & Thumbnails** | `https://i.4cdn.org/{board}/{tim}{ext}` (`image_base`) | `https://8chan.moe/.media/{sha256}.{ext}` & `/.media/t_{sha256}` |
| **Frontend Static Assets** | `https://s.4cdn.org/...` (`static_base`) | `https://8chan.moe/.static/...` & `/.global/...` |
| **Form / Posting / Auth API** | `https://sys.4chan.org/...` (`sys_base`) | `https://8chan.moe/{functionName}.js?json=1` |
| **Live Push Updates** | None (HTTP polling only) | Optional WebSocket (`wss://8chan.moe:{wsPort}`) or SSE (`Aleph/static/js/autoUpdater.js` L319–384) |
| **Primary Cookie Domain** | `4chan.org` (+ aliases `4channel.org`, `4cdn.org`) | `8chan.moe` (single root domain; also `.onion` mirror detected via `.endsWith('.onion')` in `Aleph/static/js/thread.js` L729) |

### Impact on `ChanSite` ([endpoint.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/api/endpoint.rs#L12-L305))
- `ChanSite` currently stores four base URL strings (`api_base`, `image_base`, `static_base`, `sys_base`) and assumes **4chan URL templates** in all helper methods (`thread_url` builds `/{board}/thread/{no}.json`, `image_url` builds `/{board}/{tim}{ext}`, `post_url` builds `/{board}/post`, `ChanSite::custom` defaults `sys_base` to `https://sys.4chan.org`, and `cookie_domain_spec` hardcodes `.with_default_bare_cookie_name("4chan_pass")`).
- As anticipated in [ADR 0010](file:///home/arya/src/rschan/rschan/docs/adr/0010-deepen-shell-core-chan-repository-and-session-revisions.md#L8) (*"omitting speculative `SiteDialect` or `ArchiveEngine` traits until a second wire protocol exists"*), `ChanSite` now has a concrete second wire protocol and needs an explicit engine/protocol discriminator (e.g. `ChanProtocol::FourChan` vs `ChanProtocol::LynxChan`, with `ChanSite::eight_chan_moe()` presetting all bases to `"https://8chan.moe"`).

---

## 3. URL Routing & Board URI Rules

### 3.1 Board URI Character Set & Length
- **Primary source** (`LynxChan/doc/Model.txt` L7, `LynxChan/doc/Form.txt` L186, `Aleph/static/pages/posting.html` L33):
  - `boardUri` allows **up to 32 characters** (`[a-z0-9_]`, lowercase on creation; `requestHandler.js` L226 checks `!/\W/.test(piece)`).
  - User-created boards on `8chan.moe` routinely exceed 16 characters (e.g. `/christianity/`, `/cyberpunk/`, `/programming/`, etc.).
- **Current `rschan` gap**:
  - `is_valid_board_code` in [endpoint.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/api/endpoint.rs#L317-L323) enforces `code.len() <= 16`. Raising this limit to `code.len() <= 32` is required.
  - `encode_cross_thread_child_key` in [post.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/api/post.rs#L22-L60) already falls back cleanly to 60-bit FNV-1a hashing whenever `board.len() > 5`, so `VirtualStream` synthetic child keys already handle 32-char board URIs.

### 3.2 Complete Endpoint Comparison

| Resource | 4chan | `8chan.moe` / LynxChan | Primary Source |
| :--- | :--- | :--- | :--- |
| **Board Index HTML (p1)** | `/{board}/` | `/{boardUri}/` or `/{boardUri}/index.html` | `doc/Paths.txt` L26, `requestHandler.js` L430–443 |
| **Board Index HTML (p2+)** | `/{board}/{page}` | `/{boardUri}/{page}.html` (`1`-indexed) | `doc/Paths.txt` L27, `Aleph/static/js/board.js` L180 |
| **Board Index JSON** | `/{board}/{page}.json` (`1.json`…) | `/{boardUri}/{page}.json` (`1.json`…) | `doc/Json.txt` L3, L120 (`JSO_ID::03`) |
| **Catalog HTML / JSON** | `/{board}/catalog` / `/{board}/catalog.json` | `/{boardUri}/catalog.html` / `/{boardUri}/catalog.json` | `doc/Paths.txt` L35, `doc/Json.txt` L200 (`JSO_ID::04`) |
| **Thread HTML** | `/{board}/thread/{no}[/{slug}]#p{post}` | `/{boardUri}/res/{threadId}.html#{postId}` (quote-open: `#q{postId}`; last-N view: `/{boardUri}/last/{threadId}.html`) | `doc/Paths.txt` L34, `Aleph/static/js/posting.js` L871–880, `qr.js` L22–28 |
| **Thread JSON** | `/{board}/thread/{no}.json` | `/{boardUri}/res/{threadId}.json` | `doc/Json.txt` L38 (`JSO_ID::02`), `Aleph/static/js/thread.js` L124 |
| **Threads Stub List** | `/{board}/threads.json` | *Does not exist* (use `/{boardUri}/catalog.json`) | `doc/Json.txt` |
| **Boards Directory JSON** | `/boards.json` (single static file) | **3 endpoints** (no `/boards.json`):<br>1. `GET /index.json` (`topBoards[]` only)<br>2. `GET /boards.js?json=1&page={n}` (paginated `boardsPerPage`)<br>3. `GET /webring.json` or `GET /addon.js/webring` (returns **all** indexed local boards in one response) | `doc/Json.txt` L10 (`JSO_ID::01`), `src/be/form/boards.js` L121–179, `webring/index.js` L63–110, L246–312, L476–499 |
| **Board Rules JSON** | In `/boards.json` metadata | `GET /{boardUri}/rules.json` (`string[]`) | `doc/Json.txt` L220 (`JSO_ID::05`) |
| **Board Archive List** | `GET /{board}/archive.json` (`u64[]`) | `GET /archives.js?json=1&boards={boardUri}&page={n}` (`{ status, data: { pages, threads } }`) | `doc/Form.txt` L1402 (`PAG_ID::83`), `src/be/form/archives.js` L9–37 |
| **Overboard / Multiboard** | None in JSON API | `/overboard/1.json`, `/sfw/1.json`, `/{b1}+{b2}/1.json` | `doc/Json.txt` L3, `jsonBuilder.js` L618–631, `Aleph/templates/content/header.html` L10–11 |

### 3.3 URL & Quote-Href Parser Gaps in `bough-plugin-chan`
1. `parse_target_url_with_post_and_archives` ([endpoint.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/api/endpoint.rs#L389-L531)):
   - `strip_recognized_chan_host` (L325–339) only recognizes `4chan.org` / `4channel.org` / `a.4cdn.org`. It must match `8chan.moe` (and configured `ChanSite` hosts).
   - Path matching (L467–509) only accepts `/{board}/thread/{no}` and `/{board}/catalog`, rejecting `.html` suffixes (`catalog.html`, `index.html`, `2.html`) and LynxChan thread paths (`/{board}/res/{threadId}.html`, `/{board}/res/{threadId}.json`, `/{board}/last/{threadId}.html`).
   - Fragment parsing (`parse_fragment_post_key`, L371–385) already strips leading `p`/`P`/`q`/`Q` and parses bare `#12345` and `#q12345`!
2. `parse_quote_href_target` ([post.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/api/post.rs#L1260-L1327)):
   - Line 1291 hardcodes `let [board_raw, "thread", thread_str, ..] = segs.as_slice()`.
   - On LynxChan (`postingOps/common.js` L627–630, L650–653), quote anchors have `href="/{board}/res/{threadId}.html#{postId}"`. Supporting `["res" | "thread" | "last", thread_str, ..]` with `.strip_suffix(".html")` allows `extract_html_quote_targets` to preserve exact server-resolved `(board_code, thread_no, post_no)` triples out of the box.

---

## 4. JSON Schemas & Field-by-Field Mapping vs. 4chan

### 4.1 Thread & Board Page Envelope Differences
1. **OP-at-Root Thread Structure (`/{boardUri}/res/{threadId}.json`)**:
   - **4chan**: `{ "posts": [ { "no": 100, "resto": 0, ... }, { "no": 101, "resto": 100, ... } ] }`.
   - **LynxChan** (`jsonBuilder.js` L173–290, `Aleph/types/ThreadJson.ts` L57–103): The root JSON object **is** the OP (`threadId`, `subject`, `message`, `markdown`, `creation`, `files[]`, `pinned`, `locked`, `cyclic`, `autoSage`, `archived`, plus board-level metadata `boardName`, `boardDescription`, `maxMessageLength`, `maxFileCount`, `maxFileSize`, `captcha`, `forceAnonymity`, `textBoard`, `flagData`, `uniquePosters`, `wsPort`, `wssPort`), and its `"posts"` array contains **replies only** (`postId`, no `threadId` field on each reply).
   - **ID Counter Invariant** (`doc/Model.txt` L11, L95, L151): Threads (`threadId`) and replies (`postId`) share a single per-board monotonic integer sequence (`lastPostId`), just like 4chan `no`. An OP's post number is `threadId` (`posting.js` L267: `post.op = post.threadId === post.postId`).
2. **Board Index Page (`/{boardUri}/{page}.json`)**:
   - **4chan**: `{ "threads": [ { "posts": [ OP, ...preview_replies ] } ] }`.
   - **LynxChan** (`jsonBuilder.js` L398–465): `{ "pageCount": N, "boardName": "...", "boardDescription": "...", "settings": [...], "maxMessageLength": ..., "maxFileCount": ..., "maxFileSize": "...", "globalCaptcha": bool, "captchaMode": 0|1|2, "flagData": [...], "threads": [ { /* OP fields at thread object root */, "omittedPosts": N, "omittedFiles": M, "posts": [ ...preview_replies ] } ] }`.
3. **Catalog (`/{boardUri}/catalog.json`)**:
   - **4chan**: Paged array `[ { "page": 1, "threads": [ CatalogThread, ... ] }, ... ]`.
   - **LynxChan** (`jsonBuilder.js` L467–505, `Aleph/types/CatalogJson.ts` L4–22): Flat unpaged **top-level JSON array** `[ { "threadId": 100, "page": 1, "postCount": 12, "fileCount": 4, "subject": "...", "message": "...", "markdown": "...", "thumb": "/.media/t_...", "mime": "image/png", "locked": false, "pinned": false, "cyclic": false, "autoSage": false, "lastBump": "2026-..." }, ... ]`.
   - Note two LynxChan `catalog.json` subtleties:
     - `creation` is **not** present in `catalog.json` — only `lastBump` (ISO-8601 string) and monotonic `threadId` (`Aleph/static/js/catalog.js` L272–276 sorts `"Date"` by `threadId`).
     - `fileCount` in `catalog.json` counts **reply files only** (excluding OP's `files[]`), per `doc/Json.txt` L207 and `doc/Model.txt` L104.

### 4.2 Field-by-Field Post / Thread Mapping

| Concept | 4chan (`Post` in [post.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/api/post.rs#L110-L199)) | `8chan.moe` / LynxChan (`ThreadJson.ts`) | Conversion Notes for `bough-plugin-chan` |
| :--- | :--- | :--- | :--- |
| **Post Number** | `no: u64` | OP: `threadId: u64`; Reply: `postId: u64` | Normalize OP `no = threadId`, Reply `no = postId`. |
| **Parent Thread** | `resto: u64` (`0` on OP) | Implicit (`0` for root OP, parent `threadId` for `posts[]`) | Set `resto = 0` on OP, `resto = threadId` on replies. |
| **Timestamp** | `time: u64` (Unix seconds) + `now: Option<String>` | `creation: String` (ISO-8601 UTC, e.g. `"2026-11-28T02:42:39.123Z"`) | Parse RFC 3339 / ISO-8601 to Unix seconds `u64`; format `now` display string. |
| **Author & Tripcode** | `name: String` + `trip: Option<String>` | `name: String` (`"Anonymous"` or `"Name#trip"` / `"Name##securetrip"`) | Split `name` on first `#` (`##` -> `!!secure`, `#` -> `!trip`) per `postingOps/common.js` L203–255 & `Aleph/static/js/posting.js` L345–349. |
| **Email / Sage** | Not in 4chan JSON (only form input) | `email: Option<String>` (note: `moe_modifications/sage_box.js` L27–32 clears `email` to `null` when `"sage"` so sage isn't leaked unless typed in email) | Optional mailto/sage indicator if `email.as_deref() == Some("sage")`. |
| **Staff Role** | `capcode: Option<String>` | `signedRole: Option<String>` (e.g. `"Board owner"`, `"Board volunteer"`, `"Global mod"`) | Map `signedRole` into `capcode` (or role badge). |
| **Poster ID** | `id: Option<String>` | `id: Option<String>` (6-char hex string; may rotate per time epoch via `moe_modifications/rotate_ids.js`) | Maps 1:1 to `Post::id` (`#rrggbb` hex color in Aleph `posting.js` L858). |
| **Location / Custom Flag** | `country: Option<String>` (`"US"`), `country_name: Option<String>` | `flag: Option<String>` (**URL path**, e.g. `"/.static/flags/us.png"` or `"/{board}/flags/{id}"`), `flagCode: Option<String>` (`"-us"`), `flagName: Option<String>` | **Cannot** assume `{static_base}/image/country/{code}.gif`! Must resolve `flag` relative to `site` origin and key local flag cache by sanitized `flag` path/slug. |
| **Subject** | `sub: Option<String>` (HTML-escaped) | `subject: Option<String>` (HTML-escaped via `cleanHTML`) | Maps 1:1 to `Post::sub`. |
| **Comment Body** | `com: Option<String>` (HTML only) | **Both** `message: String` (raw text) and `markdown: String` (server HTML) | Store `markdown` (or normalized HTML) + preserve `<a class="quoteLink" href="...">` targets. |
| **Thread State Flags** | `sticky`, `closed`, `archived`, `bumplimit`, `imagelimit` (`Option<u8>`) | `pinned: bool`, `locked: bool`, `archived: bool`, `autoSage: bool` (bumplocked), `cyclic: bool`, `trash: bool` | Map `pinned -> sticky`, `locked -> closed`, `archived -> archived`, `autoSage -> bumplimit`; add `cyclic: bool` badge (`🔄` pruning old replies instead of auto-saging, `doc/Model.txt` L97). |
| **Ban / Edit Notices** | Public ban HTML inside `com` | `banMessage: Option<String>`, `lastEditTime: Option<String>`, `lastEditLogin: Option<String>` | Render `banMessage` (red bold footer) and edit timestamp notice when present (`Aleph/static/js/posting.js` L702–721). |
| **Attachments** | Flat single-file fields (`tim`, `filename`, `ext`, `fsize`, `md5`, `w`, `h`, `tn_w`, `tn_h`, `spoiler`) | `files: Vec<LynxFile>` (`0..=maxFileCount`, commonly up to 5 files/post) | **Requires multi-attachment model** (Section 5). |

---

## 5. Multi-File Attachments & Content-Addressed Media (`files[]`)

### 5.1 `files[]` Wire Schema & URL Rules
Per `LynxChan/src/be/engine/jsonBuilder.js` (L58–87) and `uploadHandler.js` (L164–178, L249, L308, L355, L408–424, L521–565, L744–768):

```json
{
  "originalName": "diagram.png",
  "path": "/.media/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
  "thumb": "/.media/t_9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
  "mime": "image/png",
  "size": 284910,
  "width": 1920,
  "height": 1080
}
```

Critical differences from 4chan's `{tim}{ext}` / `{tim}s.jpg` model:
1. **0 to $N$ attachments per post** (`maxFileCount` per board, `ThreadJson.ts` L41, L77, L95). Both OPs and replies carry `files: Vec<File>`.
2. **Content-addressed SHA-256 paths (`/.media/...`)**:
   - `path` is `/.media/{sha256}.{ext}` (or `/.media/{sha256}` if MIME has no mapped extension). Even though `file.sha256` is omitted from unauthenticated JSON (`jsonBuilder.js` L76–78), **the 64-hex SHA-256 digest is embedded directly in `file.path`** whenever `path` starts with `"/.media/"`!
   - Identical files uploaded across different threads/boards deduplicate onto the exact same `/.media/{sha256}.{ext}` path via `uploadReferences` (`uploadHandler.js` L529–560).
3. **Extensionless thumbnail URLs (`/.media/t_{sha256}`)**:
   - Generated thumbnails in GridFS/disk are addressed at `/.media/t_{sha256}` **with NO file extension in the URL** (`uploadHandler.js` L249, L308, L355; `moe_modifications/video_thumbs.js` L51). Their actual binary format is JPEG, PNG, or GIF depending on `thumbExtension` and source MIME.
   - Small images (`width <= thumbSize && height <= thumbSize`) set `file.thumb = file.path` (`uploadHandler.js` L422, L438).
   - Spoilered files overwrite `file.thumb` directly on the server with `"/spoiler.png"` (or `/{boardUri}/custom.spoiler`, `uploadHandler.js` L749–760; `Aleph/static/js/thread.js` L431 checks `f.thumb.includes('spoiler')`).
   - Non-visual / audio / generic files without generated thumbnails use `"/audioGenericThumb.*"`, `"/genericThumb.*"`, or `"/.global/mimeThumbs/{id}"` (`uploadHandler.js` L414–420), and lack numeric `width`/`height` (`null` or omitted).
4. **Thumbnail dimensions**:
   - Unlike 4chan (`tn_w`, `tn_h`), LynxChan JSON omits thumbnail dimensions; `moe_modifications/prevent_reflow.js` (L9–25, L84) and `Aleph/static/js/posting.js` (L967–983) compute aspect-fitted display bounds client-side (`125x125` if spoiler/generic, else `min(220 / width, 220 / height, 1.0)` on posts and `max_size = 128` on catalog).
5. **Broader MIME types** (`Aleph/static/pages/about.html` L29, `thumbs.js` L64–66):
   - `8chan.moe` accepts `jpeg`, `jpg`, `png`, `gif`, `webp`, `bmp`, `ogg` (`audio/ogg`), `webm` (`video/webm` and `audio/webm`), `mp4`, and `txt`.
   - `ArchiveStore::check_magic_bytes_slice` ([archive_store.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/archive_store.rs#L146-L158)) currently checks only JPEG, PNG, GIF, WEBP, WebM/MKV (`\x1A\x45\xDF\xA3`), and MP4/MOV (`ftyp`). It must also recognize `BMP` (`b"BM"`), `OGG` (`b"OggS"`), and SVG/text placeholders (or scope image-raster magic checks vs external-player/download media).

### 5.2 Architectural Impact on `Post`, `MediaQuery`, & UI Views
- **Model (`PostAttachment`)**: Introduce a `PostAttachment` struct (`original_name`, `media_url_or_path`, `thumb_url_or_path`, `mime`, `size`, `width`, `height`, `sha256`, `tim`, `ext`, `spoiler`) and `attachments: Vec<PostAttachment>` on `Post` (or project `files[0]` to legacy fields during migration while exposing `post.attachments()` everywhere).
- **`MediaQuery` & `VirtualStream` expansion state**:
  - `MediaQuery::ThreadThumbnail` / `ThreadOriginal` / `BoardThumbnail` / `BoardOriginal` ([repository.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/repository.rs#L111-L139)) currently take `post: &Post` with no attachment index. Adding `attachment_idx: usize` (default `0`) disambiguates `0..files.len()`.
  - `UniversalCardSpec` (`bough-core`) and `PostCard` (`ChanIcedView` / `ChanEguiView` / `PostScreenshot`) currently assume a single `CardMediaSpec` slot per card; multi-file posts need either a multi-attachment strip/grid inside the card media region or indexed per-attachment expand/open controls (`Aleph/static/pages/posting.html` L426–427 cycles attachments with `Tab`/`ArrowLeft`/`ArrowRight`).

---

## 6. Comment Markup & Rich Text Dialect

LynxChan provides **both** raw `message` and server-compiled HTML `markdown` (`jsonBuilder.js` L132–133, L190–191).

### 6.1 Upstream LynxChan + `8chan/moe_modifications` Markup Rules

| Syntax in `message` | Emitted HTML in `markdown` | Source |
| :--- | :--- | :--- |
| `>>123` | `<a class="quoteLink" href="/{board}/res/{thread}.html#123">&gt;&gt;123</a>` | `postingOps/common.js` L642–660 |
| `>>>/b/456` | `<a class="quoteLink" href="/b/res/{thread}.html#456">&gt;&gt;&gt;/b/456</a>` | `postingOps/common.js` L613–635 |
| `>>>/b/` | `<a href="/b/">&gt;&gt;&gt;/b/</a>` | `postingOps/common.js` L637–640 |
| `>greentext` | `<span class="greenText">&gt;greentext</span>` | `postingOps/common.js` L114–116, L451 |
| `<pinktext` | `<span class="pinkText">&lt;pinktext</span>` | `moe_markdown.js` L6–9, L77 |
| `==redtext==` | `<span class="redText">redtext</span>` | `postingOps/common.js` L118–122, L452 |
| `'''bold'''` / `''italic''` | `<strong>bold</strong>` / `<em>italic</em>` | `postingOps/common.js` L124–130, L453–455 |
| `__underline__` / `~~strike~~` | `<u>underline</u>` / `<s>strike</s>` | `postingOps/common.js` L132–138, L456–457 |
| `[spoiler]x[/spoiler]` / `**x**` | `<span class="spoiler">x</span>` | `postingOps/common.js` L140–152, L458–459 |
| `(((echoes)))` | `<span class="echoText">(((echoes)))</span>` | `moe_markdown.js` L11–13, L75 |
| `///slanted\\\` | `<span class="slopedText">///slanted\\\</span>` | `moe_markdown.js` L15–17, L76 |
| `[moe]x[/moe]` / `[doom]x[/doom]` / `[board]x[/board]` | `<span class="moeText">x</span>` / `<span class="doomText">x</span>` / `<span class="boardText">x</span>` | `moe_markdown.js` L19–37, L78–80 |
| `[aa]x[/aa]` | `<span class="aa">x</span>` | `postingOps/common.js` L478–503 |
| `[code]x[/code]` | `<span class="inlineCode\|blockCode"><code>...hljs spans...</code></span>` | `moe_modifications/syntax_highlighting.js` L40–56 |
| `/roll{2d6+1}` | `<span class="diceRoll" title="2, 4">2d6+1 = 7</span>` | `moe_markdown.js` L39–70, L82 |
| `$$...$$` / `\[...\]` | Server-rendered KaTeX (`<span class="katex"><span class="katex-mathml">...</span><span class="katex-html" aria-hidden="true">...</span></span>`) | `moe_modifications/latex.js` L59–94 |
| `magnet:?xt=urn:...` | `<span class="magnetLink"><a href="    magnet:?...">hash</a></span>` | `moe_markdown.js` L24–26, L81 |
| `https://...` | `<a target="_blank" href="...">...</a>` with `[_='~*]` encoded as `&#95;`, `&#61;`, **`&#8216;`** (`‘`), `&#126;`, `&#42;` | `postingOps/common.js` L41–47, L577–591 |

### 6.2 Three Important Parsing Quirks in `markdown`
1. **Literal `\n` line breaks**: LynxChan joins lines with literal `\n` (`postingOps/common.js` L474, L662), **not** `<br>`. `clean_html_comment` in [post.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/api/post.rs#L1363-L1385) already preserves literal `\n`, so line breaks survive cleanly.
2. **URL `'` mangling (`&#8216;`)**: `postingOps/common.js` L44 replaces ASCII `'` inside URLs with `&#8216;` (Unicode `‘` U+2018) to avoid triggering `''italic''` regexes! Decoding `markdown` entities turns `'` in URLs into `‘` unless normalized back or read from `message`.
3. **KaTeX dual MathML + HTML tree**: `moe_modifications/latex.js` emits both `<span class="katex-mathml">` (containing `<mtext>` + `<annotation encoding="application/x-tex">`) and `<span class="katex-html" aria-hidden="true">`. Naive tag stripping concatenates the formula three times! Stripping `aria-hidden="true"` subtrees (or `<annotation>`/MathML duplicates) keeps plaintext/selectable rendering readable.
4. **Server-resolved cross-thread `quoteLink`s**: Unlike 4chan (where dead/cross-thread `>>post` links often lack `thread_no` in HTML), LynxChan aggregates `posts` in MongoDB during post creation (`postingOps/common.js` L741–776) and writes the exact `/{boardUri}/res/{threadId}.html#{postId}` into `markdown`! Once `parse_quote_href_target` recognizes `/{board}/res/{thread}.html#{post}`, cross-thread and cross-board quotes resolve `thread_no` in 1 step with zero index/archive guesswork.

---

## 7. Anti-Bot Gate (`POWBlock`), Conditional HTTP, Caching & Rate Limits

### 7.1 Edge `POWBlock` Anti-Bot Gate (Critical Transport Finding)
A single unauthenticated probe to `https://8chan.moe` returned:
- Status: **`HTTP/3 200`** (or `403` fallback for some JSON routes per `Aleph/static/js/api.js` L246)
- Headers: `x-powblock-status: required`, `content-type: text/html`, `via: 1.1 Ayanami (Varnish/7.5), 1.1 ...node.bfcdn.host (Varnish/7.7)`
- Body: `<title>POWBlock Check…</title>` (browser JS gate served via `/.NULL/POW` iframe in `Aleph/static/js/api.js` L16, L245–357).

**Impact on `ChanClient` ([client.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/api/client.rs#L325-L348)) & `CookieStore` ([cookie.rs](file:///home/arya/src/rschan/rschan/crates/bough-core/src/cookie.rs#L27-L58))**:
- `ChanClient::is_cloudflare_challenge_response` currently returns `false` unless `status == 403 || status == 503`! When `8chan.moe` returns `HTTP 200` with `x-powblock-status: required` and `text/html`, `ChanClient` currently treats it as `TransportOutcome::Ok(html_body)`, causing a cryptic `JSON parse error: expected value at line 1 column 1` instead of showing the anti-bot clearance banner!
- **Required fix (strictly zero-bypass, honoring [ADR 0008](file:///home/arya/src/rschan/rschan/docs/adr/0008-origin-scoped-cookie-store-and-cloudflare-clearance.md))**:
  1. Detect `headers.get("x-powblock-status").eq_ignore_ascii_case("required")` or `<title>POWBlock Check` (even on `HTTP 200`) and map it to `TransportOutcome::CloudflareChallenge` (or generalized `AntiBotChallenge`) so the user gets Bough's standard *"Open in Browser -> Import Cookies"* banner without ever attempting automated PoW solving.
  2. Include `8chan.moe`'s clearance cookies (any `powblock` / gateway clearance cookie names, plus `captchaid`/`captchaexpiration` if appropriate, while keeping `login`/`hash` as `CookieClass::Account`) in `CookieDomainSpec::with_access_cookies(...)` so `PrivateTab`s can read `8chan.moe` without leaking staff/board-owner `login`/`hash` cookies.

### 7.2 Conditional HTTP (`If-Modified-Since` Exact-String Caveat!)
- **Primary source** (`LynxChan/src/be/engine/cacheHandler.js` L580, L864, L920, L1121, L1134; `gridFsHandler.js` L666, L810–813; `Aleph/static/js/api.js` L155–187):
  - LynxChan emits `Last-Modified: <UTC string>` (and **no `ETag`**).
  - In `cacheHandler.js` L864 & L1134 (`toSend.lastModified === task.lastSeen`) and `gridFsHandler.js` L810 (`req.headers['if-modified-since'] === lastModified.toUTCString()`), LynxChan checks `If-Modified-Since` using **strict string equality (`===`)**, NOT chronological `>=` comparison!
- **Impact on `ArchiveStore::if_modified_since` ([archive_store.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/archive_store.rs#L221-L230))**:
  - Today `rschan` formats the **local filesystem `mtime`** of `thread.json` via `httpdate::fmt_http_date(modified)` and sends that as `If-Modified-Since`. Because local disk write time is 1–3 seconds later than LynxChan's cached `Last-Modified` header string, `===` on LynxChan will **always evaluate to `false`**, defeating `304 Not Modified` on every poll!
  - Persisting/caching the exact `Last-Modified` response header per URL (matching `Aleph/static/js/api.js` L185–186) guarantees true `304 Not Modified` hits against both Varnish and LynxChan.
- **Polling Cadence**: Aleph polls active threads every `10s` (`thread.js` L4, L691) and catalog every `5s` with exponential backoff up to `600s` when idle (`catalog.js` L16, L165, L198). `rschan`'s default `1,000 ms` API spacing and `30s` (`>= 10s` min) thread auto-update interval are completely gentle and compatible.

---

## 8. Posting, Deletion, CAPTCHA & Block Bypass (`/*.js?json=1`)

All write/form endpoints use `POST /{functionName}.js?json=1` with `multipart/form-data` and return `{ "status": "...", "data": ... }` (`LynxChan/doc/Form.txt` L1–35, `Aleph/static/js/api.js` L763–908):

### 8.1 Creating Threads & Replies
- **New Thread**: `POST /newThread.js?json=1` (`src/be/form/newThread.js`, `Aleph/static/js/board.js` L125–129)
  - Fields: `boardUri` (mandatory), `message` (mandatory on new threads in LynxChan!), `subject` (`<= 128`), `name` (`<= 32`), `email` (`<= 64`), `password` (`<= 8` chars — note `rschan` currently generates 10-char default passwords in [settings.rs](file:///home/arya/src/rschan/rschan/crates/bough-plugin-chan/src/model/settings.rs#L389-L390), which must be truncated/capped to `<= 8` for LynxChan!), `spoiler` (truthy), `noFlag` (truthy), `flag` (flag ID), `captcha` (answer or solved `captchaid`), `files` (0..N multipart file parts named `"files"`).
  - Success response: `{ "status": "ok", "data": 12345 }` where `data` is the new `threadId` (`u64`).
- **Reply**: `POST /replyThread.js?json=1` (`src/be/form/replyThread.js`, `Aleph/static/js/thread.js` L615–633)
  - Same fields plus `threadId` (mandatory) and `8chan.moe`'s `sage` boolean (`moe_modifications/sage_box.js` L10–15: sets `email = "sage"` for bumplock without displaying `mailto:sage`). Either `message` or at least 1 file is mandatory.
  - Success response: `{ "status": "ok", "data": 12389 }` where `data` is the new `postId` (`u64`).
- **Optional Pre-Upload SHA-256 Deduplication** (`Aleph/static/js/postCommon.js` L734–797, `api.js` L888–899):
  - `POST /checkFileIdentifier.js?json=1&identifier={sha256_hex}` returns `{ "status": "ok", "data": true | false }`. If `true`, the client can omit uploading the binary payload and send `fileSha256`, `fileMime`, `fileSpoiler`, `fileName` form fields instead; sending raw `files` multipart parts directly also works (`doc/Form.txt` L44).

### 8.2 Post & Media Deletion
- `POST /contentActions.js?json=1` (`src/be/form/contentActions.js` L31–49, L82–115, `Aleph/static/js/postCommon.js` L1012–1024):
  - Fields: `action = "delete"`, `password` (`<= 8` chars), optional `deleteUploads = "true"` (file-only deletion), plus a dynamic checkbox field whose **parameter name** is `"{boardUri}-{threadId}"` (to delete an OP/thread) or `"{boardUri}-{threadId}-{postId}"` (to delete a reply) with value `"true"`.
  - Response: `{ "status": "ok", "data": { "removedThreads": 0, "removedPosts": 1 } }`.

### 8.3 CAPTCHA & Block Bypass Architecture
1. **Board CAPTCHA Requirement**:
   - Thread JSON exposes `captcha: boolean` (`jsonBuilder.js` L240–242) and board page JSON exposes `globalCaptcha: boolean` + `captchaMode: 0 | 1 | 2` (`0` = disabled, `1` = new threads only, `2` = all posts). Many boards on `8chan.moe` have `captchaMode = 0` or `1` once the user holds a valid `bypass` cookie (`Aleph/static/pages/posting.html` L54–58).
2. **LynxChan Image CAPTCHA (`GET /captcha.js`)** (`src/be/form/captcha.js` L8–28, `captchaOps.js` L318–352, L562–644, `Aleph/static/js/captchaUtils.js` L145–162):
   - `GET /captcha.js` responds `302 Found` -> `Location: /.global/captchas/{24-char-hex-id}` (`300x100` distorted JPEG) and sets `Set-Cookie: captchaid={24-hex-id}{88-base64-session}` (112 chars total) and `Set-Cookie: captchaexpiration=<UTC>`.
   - User types the **6-character hex answer**. Either pass the 6-char answer in `captcha` along with the `captchaid` cookie, OR pre-validate via `POST /solveCaptcha.js?json=1` (`captchaId`, `answer`) which extends expiration to 1 hour and allows passing the 112-char `captchaid` as `captcha` (`Aleph/static/js/thread.js` L655–665).
3. **Block Bypass (`bypass` cookie)** (`src/be/engine/bypassOps.js`, `src/be/form/renewBypass.js`, `Aleph/static/js/bypassUtils.js`):
   - If posting returns `status: "bypassable"` (or `POST /blockBypass.js?json=1` reports `{ mode: 2, valid: false }` or `!validated`), posting requires a `bypass` cookie.
   - `POST /renewBypass.js?json=1` (with `captcha` solved from `/captcha.js`) sets `Set-Cookie: bypass={24-hex-id}{344-base64-session}[{344-base64-pbkdf2-hash}]`.
   - When `bypassMode` has PoW disabled (`bypass.length <= 372`), the `bypass` cookie is immediately active after solving the single CAPTCHA (`postCommon.js` L840). When attack-mode PoW is active (`bypass.length > 372`, `posting.html` L60–69), the server requires `POST /validateBypass.js?json=1` — per project anti-bot policy, `rschan` **must never** compute bypass PoW automatically; instead, importing the browser's `bypass` cookie via `SharedCookieStore` (`import-cookies --from-browser` or clipboard import) immediately supplies an already-validated `bypass` cookie!

---

## 9. Multi-Site Namespace & `ArchiveStore` / SQLite Implications

Today `bough-plugin-chan` assumes a **single active `ChanSite`** across storage, caches, routes, and external archives:

| Subsystem | Current Single-Site Assumption | Collision / Failure with `8chan.moe` | Recommended Design Direction |
| :--- | :--- | :--- | :--- |
| **`ChanRoute` (`tab.rs` L10–60)** | `Board`, `Thread`, `Catalog` already have `site: String`, **but** `ChanRoute::canonical_uri()` formats `"/{board}/thread/{no}"` without `site`, and `ChanRoute::Archive` has no `site` filter. | 4chan `/v/thread/12345` and `8chan.moe` `/v/res/12345` produce identical `canonical_uri`s and collide in `RouteHistory` / IPC URL open. | Namespace non-default or all canonical URIs by site host/slug (e.g. `https://8chan.moe/v/res/12345.html` or `chan://8chan.moe/v/thread/12345`) and dispatch per-tab `site` in `ChanCore`. |
| **`ChanRepository` & `PublicRepoCaches` (`repository.rs` L141–255)** | Owns a single `ChanClient` and keys `cross_threads`, `post_to_thread`, `negative_cross_posts`, and `board_you_posts` by `(board, u64)`. | `/g/` or `/v/` post IDs on `8chan.moe` collide in RAM with 4chan `/g/` and `/v/` post IDs! | Key repository caches by `(site_id, board, u64)` (or hold a per-site `ChanClient` map inside `ChanRepository`). |
| **`ArchiveStore` Disk Layout (`archive_store.rs` L232–266, L325–340)** | `{storage_dir}/{board}/{YYYY-MM}/{thread_no}/` with `{tim}{ext}` and `thumbnails/{tim}s.jpg`. | 1. Board `/v/` on `8chan.moe` merges into 4chan's `{storage_dir}/v/` folder.<br>2. LynxChan posts have no `tim` and have `0..N` `files[]` + extensionless `t_{sha256}` thumbnails. | 1. Partition non-4chan sites under `{storage_dir}/sites/{site_slug}/{board}/{YYYY-MM}/{thread_no}/` (preserving legacy root `{storage_dir}/{board}/...` for `"4chan"` backward compatibility!).<br>2. Name multi-file originals `{sha256}.{ext}` (or `{post_no}_{idx}_{sha256_short}.{ext}`) and thumbnails `thumbnails/t_{sha256}.{sniffed_ext}` using magic-byte extension detection. |
| **SQLite `archive.db` (`db.rs` L124–177)** | `threads PRIMARY KEY (board, thread_no)`, `user_posts PRIMARY KEY (board, post_no)`, `post_index PRIMARY KEY (board, post_no)`. | Primary-key overwrites between 4chan `/v/` and `8chan.moe` `/v/` in `threads`, `(You)` `user_posts`, and `post_index`! | Add `site TEXT NOT NULL DEFAULT '4chan'` to `threads`, `user_posts`, and `post_index` composite primary keys (with non-destructive migration for existing `archive.db` files). |
| **`is_fully_archived` (`db.rs` L229–231)** | Checks `tim.is_some()` -> `{tim}{ext}` exists on disk. | Misses `attachments[1..]` on multi-file posts. | Check **all** `post.attachments()` on every post in `thread.json`. |
| **FoolFuuka `ExternalArchive`s (`client.rs` L1–4, ADR 0007)** | Queries `desuarchive.org`, `arch.b4k.dev`, `palanq.win`, etc. on any `404` or deadlink. | A `404` on `8chan.moe` `/v/` thread `50000` would fetch 4chan `/v/` thread `50000` from FoolFuuka! | Gate FoolFuuka `ExternalArchiveProvider` fallback strictly to `site == 4chan` (or site-scoped archive providers); for LynxChan, optionally query `/archives.js?json=1&boards={boardUri}` if live `res/{id}.json` 404s. |

---

## 10. Recommended Phased Implementation Slice Order

1. **Phase 1 — Multi-Site Identity, `POWBlock` Clearance Detection & Read-Only Browsing**:
   - Add `ChanProtocol::{FourChan, LynxChan}` + `ChanSite::eight_chan_moe()`, raise board-code validation to 32 chars, support `/{board}/res/{id}.html` URLs & quote `href`s, detect `X-PoWBlock-Status: required` (`HTTP 200`/`403`) as an anti-bot clearance banner (`CookieStore` browser import), cache exact server `Last-Modified` strings for `304 Not Modified`, and parse LynxChan `thread`, `page`, `catalog`, and `/webring.json` / `/index.json` schemas.
2. **Phase 2 — Multi-Site `ArchiveStore` + SQLite Namespace & Multi-Attachment (`files[]`) Cards**:
   - Add `site` column/prefix isolation (`sites/8chan.moe/...` while keeping root 4chan layout intact), introduce `PostAttachment` (`Vec<PostAttachment>` on `Post`), handle content-addressed `/.media/{sha256}.{ext}` & extensionless `/.media/t_{sha256}` thumbnails + custom board flags + `BMP`/`OGG` magic bytes, and render multi-file attachments in `ChanIcedView`, `ChanEguiView`, and `PostScreenshot`.
3. **Phase 3 — LynxChan Rich Markup Polish & Posting / Deletion (`newThread.js`, `replyThread.js`, `contentActions.js`)**:
   - Strip KaTeX duplicate MathML (`aria-hidden`) & un-mangle `&#8216;` in LynxChan URLs; optionally style `<pinktext`, `==redtext==`, `[spoiler]`/`**`, `[code]`, and `/roll{...}` in `ChanLineHighlighter` / `LayoutJob`.
   - Implement `newThread.js?json=1`, `replyThread.js?json=1` (multi-file upload + `sage` option + `<= 8`-char deletion password), `/captcha.js` 6-char image CAPTCHA flow, `bypass` cookie status/import guidance, and `contentActions.js?json=1` post/file deletion.
