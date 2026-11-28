# Research: Supporting X (`x.com` / `twitter.com`) Browsing and Posting in `bough`

**Date:** 2026-11-28  
**Target Workspace:** `bough` multi-plugin browser shell (prospective `crates/bough-plugin-x`)  
**Scope:** Primary-source technical investigation of personal browser-cookie sessions (internal Web GraphQL & v1.1 media upload endpoints), unauthenticated guest/syndication endpoints, Official X API v2 (`v2.175`), `twimg.com` media delivery, and concrete architectural mapping onto `bough-core`, `bough-runtime`, `bough-iced`, and `bough-egui`.

---

## 1. Executive Summary & Backend Trade-Off Matrix

There are three distinct protocol surfaces for interacting with X (`https://x.com/` and legacy `https://twitter.com/`):

1. **Browser-Cookie Session (`OAuth2Session` + Internal Web GraphQL & `upload.x.com`) — Primary Target for Personal Desktop Use:** Reuses the user's existing logged-in desktop browser session (`auth_token` + `ct0` cookies on `.x.com`) paired with X's public web client bearer token and `x-client-transaction-id` request signing. Requires **zero** X Developer Portal setup and **zero** per-post/per-read API fees, and supports full reading (home timelines, full thread replies, search, bookmarks, NSFW/protected posts) and writing (posting, replying, quoting, liking, reposting, bookmarking, and chunked image/GIF/video uploads). Its engineering costs are rotating GraphQL `queryId` / `features` definitions, pure-Rust `x-client-transaction-id` maintenance, anti-automation heuristics (error codes `226` and `326`), and unofficial API Terms-of-Service risk.
2. **Unauthenticated Guest & Syndication (`guest/activate.json`, `cdn.syndication.twimg.com`, `publish.x.com/oembed`) — Zero-Login Fallback Only:** Useful for previewing a single public non-NSFW post URL when no cookies are configured, but **cannot** fetch conversation replies (`TweetDetail`), search (`SearchTimeline`), home timelines, NSFW/age-gated posts, or perform any write action.
3. **Official X API v2 (`https://api.x.com/2/*` with OAuth 2.0 PKCE) — Sanctioned Pay-Per-Use Alternative:** Stable, documented OpenAPI `2.175` contract with OAuth 2.0 Authorization Code + PKCE support for public native apps, but requires every user (or distributor) to create a paid X Developer Console app billed per resource (`$0.005`/post read, `$0.015`/post write, `$0.20`/post with link), restricts standard conversation search (`/2/tweets/search/recent`) to a 7-day window, and contractually prohibits permanent offline archiving of deleted/protected posts.

| Dimension | Browser-Cookie Session (`x.com/i/api/graphql`) | Unauthenticated Guest / Syndication | Official X API v2 (`api.x.com/2/*`) |
| :--- | :--- | :--- | :--- |
| **User Onboarding** | 1-click `--from-browser` import (`Firefox`/`Chrome`/etc.) via `bough`'s existing `SharedCookieStore` | Zero setup | Requires X Developer Console project, Client ID, PKCE flow, and funded credit balance |
| **Direct Monetary Cost** | `$0` (uses personal X account) | `$0` | Pay-per-use credits (`$0.005`/read, `$0.015`–`$0.20`/post; 3M reads/mo cap before Enterprise) |
| **Single Post Lookup** | Full (`TweetResultByRestId`, including NSFW & followed protected accounts) | Public non-NSFW only (`TweetResultByRestId` w/ guest token, `cdn.syndication.twimg.com`) | Full (`GET /2/tweets/{id}`) |
| **Thread / Replies** | Full threaded conversation + cursor pagination (`TweetDetail`) | **Blocked** (`401`/`403`/`404` without `auth_token`) | Indirect: `conversation_id:<id>` via `/2/tweets/search/recent` (7-day limit unless full-archive access) |
| **Home Timeline & Search** | Full (`HomeTimeline`, `HomeLatestTimeline`, `SearchTimeline`, `Bookmarks`) | **Blocked** | Home timeline (`GET /2/users/{id}/timelines/reverse_chronological`) & Search (`/2/tweets/search/recent`) |
| **Posting & Media Upload** | Full (`CreateTweet`, `DeleteTweet`, `upload.x.com/i/media/upload.json`) | **None** | Full (`POST /2/tweets`, `POST /2/media/upload/*`) |
| **Protocol Stability** | Fast-moving: `queryId` & `features` rotate on web deploys; `x-client-transaction-id` required | Medium (`cdn.syndication.twimg.com` token math stable; guest GraphQL shares `queryId` churn) | High (versioned OpenAPI `2.175` schema) |
| **Anti-Bot / Lock Risk** | Error `226` (automation flag) on writes if cookies/headers look synthetic; `326` Arkose lock on bursty behavior | Aggressive IP `429` rate limits; Cloudflare interstitials on HTML endpoints | Standard `429` `x-rate-limit-reset` windows; no Arkose challenges |
| **Offline Archiving & ToS** | Unofficial client use violates X ToS anti-scraping/automation clauses; local SQLite is user-local | Public embed/syndication; limited data | Developer Policy strictly mandates deleting removed/protected posts within 24h ("keep in sync") |

*(Sources: [X OpenAPI Spec v2.175](https://api.x.com/2/openapi.json); [`yt-dlp` `twitter.py`](https://github.com/yt-dlp/yt-dlp/blob/da452a569fb3d04091468d920f9b9e68512e0373/yt_dlp/extractor/twitter.py#L39-L158); [`gallery-dl` `twitter.py`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L1318-L1970); [`twikit` `gql.py`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/gql.py#L29-L244); [`Rettiwt-API` `Groups.ts`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/collections/Groups.ts#L8-L115); [ADR 0008](../adr/0008-origin-scoped-cookie-store-and-cloudflare-clearance.md))*

---

## 2. Browser-Cookie Session & Internal Web GraphQL Architecture (Primary Focus)

> [!IMPORTANT]
> **Fast-Moving Undocumented Surface:** X's internal web GraphQL API (`https://x.com/i/api/graphql/...`) and client-side transaction header (`x-client-transaction-id`) are undocumented first-party web client internals. Operation hashes, feature switches, and bundle layouts change without notice across X web deployments (most notably the August 2026 webpack hash expansion and October 2026 `x-web` Vite rollout documented in Sections 2.3–2.4).

### 2.1 Exact Cookie & HTTP Header Contract

Across all five inspected open-source clients (`yt-dlp`, `gallery-dl`, `twikit`, `Rettiwt-API`, and `twscrape`), X's first-party web session authentication (`OAuth2Session`) relies on a fixed public bearer token combined with session cookies and a mirrored CSRF header:

#### Required & Optional Cookies (Domain `.x.com`)

| Cookie Name | Attributes in Browser | Role in Session Auth | Primary Source Verification |
| :--- | :--- | :--- | :--- |
| **`auth_token`** | `Domain=.x.com; Path=/; Secure; HttpOnly` | Primary session credential (40-char hex token). Its presence alone distinguishes an authenticated session from a guest session. | [`yt-dlp` `twitter.py#L100-L103`](https://github.com/yt-dlp/yt-dlp/blob/da452a569fb3d04091468d920f9b9e68512e0373/yt_dlp/extractor/twitter.py#L100-L103), [`gallery-dl` `twitter.py#L27-L28`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L27-L28), [`twscrape` `account.py#L18-L19`](https://github.com/vladkens/twscrape/blob/840a475944e19d3bfccff1d4a5ec0e3a723b0c61/twscrape/account.py#L18-L19) |
| **`ct0`** | `Domain=.x.com; Path=/; Secure` (non-`HttpOnly`) | Double-submit CSRF token (32-char guest or 160-char hex authenticated token). **Must** be sent both inside the `Cookie` header AND mirrored verbatim in the `x-csrf-token` request header. If missing initially, X issues a new `ct0` via `Set-Cookie` on API responses, which must immediately update subsequent `x-csrf-token` headers. | [`yt-dlp` `twitter.py#L121`](https://github.com/yt-dlp/yt-dlp/blob/da452a569fb3d04091468d920f9b9e68512e0373/yt_dlp/extractor/twitter.py#L121), [`gallery-dl` `twitter.py#L1333-L1341`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L1333-L1341), [`gallery-dl` `twitter.py#L1907-L1909`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L1907-L1909) |
| **`twid`** | `Domain=.x.com; Path=/; Secure` | URL-encoded authenticated user identifier (`u%3D<numeric_user_id>`). Used by clients (`Rettiwt-API`) to know the logged-in user's numeric `rest_id` without an extra `/1.1/account/settings.json` call. | [`Rettiwt-API` `AuthCookie.ts#L13-L41`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/models/auth/AuthCookie.ts#L13-L41) |
| **`kdt`** | `Domain=.x.com; Path=/; Secure; HttpOnly` | Known-device token minted at login; included by `Rettiwt-API` to preserve device continuity on write requests. | [`Rettiwt-API` `AuthCookie.ts#L15-L34`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/models/auth/AuthCookie.ts#L15-L34) |
| **`lang`** | `Domain=x.com; Path=/` | Optional UI locale cookie (e.g. `en`). | — |

**Critical Cookie Hygiene Rules Verified from Primary Sources:**
1. **Domain Migration (`.x.com` vs `.twitter.com`):** All current API and web traffic runs on `https://x.com/i/api/graphql/...`, `https://api.x.com/1.1/...`, and `https://upload.x.com/i/media/upload.json` (`DOMAIN = 'x.com'` in [`twikit/constants.py#L4`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/constants.py#L4); `cookies_domain = ".x.com"` in [`gallery-dl` `twitter.py#L27`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L27)). Visiting `twitter.com` redirects via `/x/migrate?tok=...` to `x.com` ([`Rettiwt-API` `FetcherService.ts#L133-L188`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/services/public/FetcherService.ts#L133-L188)).
2. **Duplicate `ct0` Prevention:** X occasionally sets `ct0` on both `.x.com` and host-only `x.com`. If two `ct0` cookies exist in a jar while only one is mirrored in `x-csrf-token`, X rejects requests with HTTP `403` (`CSRF token mismatch`). `twikit` explicitly deduplicates `ct0` after every response ([`twikit` `client.py#L150`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/client.py#L150), [`#L217-L223`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/client.py#L217-L223)).
3. **Allowlisting Session Cookies vs. Stale Cloudflare Cookies:** `Rettiwt-API` constructs outgoing `Cookie` headers strictly from `{kdt, twid, ct0, auth_token}` ([`Rettiwt-API` `AuthCookie.ts#L31-L56`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/models/auth/AuthCookie.ts#L31-L56)). Forwarding stale `cf_clearance` / `__cf_bm` cookies from an older IP/TLS session alongside `CreateTweet` mutations is a well-known trigger for X error `226` (*"This request looks like it might be automated"*).

#### Required HTTP Request Headers

Every authenticated GraphQL (`https://x.com/i/api/graphql/...`) and internal v1.1/v2 request sends:

```http
Authorization: Bearer AAAAAAAAAAAAAAAAAAAAANRILgAAAAAAnNwIzUejRCOuH5E6I8xnZz4puTs%3D1Zv7ttfk8LF81IUq16cHjhLTvJu4FA33AGWWjCpTnA
Cookie: auth_token=<...>; ct0=<...>; kdt=<...>; twid=<...>
x-csrf-token: <exact value of ct0 cookie>
x-twitter-auth-type: OAuth2Session
x-twitter-active-user: yes
x-twitter-client-language: en
x-client-transaction-id: <per-request signed token; see Section 2.3>
Content-Type: application/json
Referer: https://x.com/
User-Agent: <OS-coherent desktop browser User-Agent matching the imported profile>
```

- **Public Web Bearer Token:** The URL-encoded token `AAAAAAAAAAAAAAAAAAAAANRILgAAAAAAnNwIzUejRCOuH5E6I8xnZz4puTs%3D1Zv7ttfk8LF81IUq16cHjhLTvJu4FA33AGWWjCpTnA` is X's universal Responsive Web OAuth2 client identifier, identical across all users and hardcoded in [`yt-dlp` `twitter.py#L43`](https://github.com/yt-dlp/yt-dlp/blob/da452a569fb3d04091468d920f9b9e68512e0373/yt_dlp/extractor/twitter.py#L43), [`gallery-dl` `twitter.py#L1357-L1359`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L1357-L1359), [`twikit` `constants.py#L1-L2`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/constants.py#L1-L2), [`Rettiwt-API` `AuthCredential.ts#L32-L33`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/models/auth/AuthCredential.ts#L32-L33), and [`twscrape` `account.py#L14`](https://github.com/vladkens/twscrape/blob/840a475944e19d3bfccff1d4a5ec0e3a723b0c61/twscrape/account.py#L14).
- **Multipart Upload Exception:** On `APPEND` chunk uploads to `https://upload.x.com/i/media/upload.json`, `Content-Type: application/json` **must** be omitted/replaced with `multipart/form-data; boundary=...` while keeping `Authorization`, `Cookie`, `x-csrf-token`, `x-twitter-auth-type`, and `Referer: https://x.com/` ([`twikit` `v11.py#L138-L158`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/v11.py#L138-L158); [`Rettiwt-API` `Media.ts#L18-L34`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/requests/Media.ts#L18-L34)).

---

### 2.2 Unauthenticated Guest, SSR Status Page & Syndication Endpoints (What Works Without Login)

Primary-source verification across `tamnd/x-cli`, `yt-dlp`, `gallery-dl`, `Rettiwt-API`, `twikit`, and `ratacat/ratacats-skills` shows four distinct unauthenticated read surfaces:

1. **Anonymous SSR `x-web` Status Page (`https://x.com/i/status/<id>` — Focal Post + ~3 Replies):**
   - Fetching `GET https://x.com/i/status/<id>` (or `/<user>/status/<id>`) with standard browser navigation headers (`Accept: text/html,...`, `Sec-Fetch-Dest: document`, `Sec-Fetch-Mode: navigate`, zero cookies and zero `x-guest-token`) returns X's SSR `x-web` HTML containing the **focal post** (with full counters including `bookmark_count` and `views.count`) **plus ~3 server-ranked replies** in two redundant planes: an inline `seroval` Relay store (`$_TSR.router=($R=>`) and `schema.org/SocialMediaPosting` microdata ([`tamnd/x-cli` `x/webpage.go#L14-L191`](https://github.com/tamnd/x-cli/blob/main/x/webpage.go#L14-L191), [`x/surfaces.go#L94-L95`](https://github.com/tamnd/x-cli/blob/main/x/surfaces.go#L94-L95)).
   - **Hard Unauthenticated Ceiling:** Those ~3 SSR replies carry **no pagination cursor**; loading deeper reply trees strictly requires `auth_token` (`TweetDetail`). On flagged/datacenter IPs, `x.com` HTML may serve a Cloudflare challenge, where `bough` must stop cleanly and fall back to Syndication.
2. **Syndication JSON Endpoint (`cdn.syndication.twimg.com/tweet-result` — Single Post + Upward Ancestor Walk):**
   - Request: `GET https://cdn.syndication.twimg.com/tweet-result?id=<tweet_id>&token=<token>`, where `token` is `((Number(twid) / 1e15) * Math.PI).toString(36).replace(/(0+|\.)/g, '')` ([`yt-dlp` `twitter.py#L1150-L1199`](https://github.com/yt-dlp/yt-dlp/blob/da452a569fb3d04091468d920f9b9e68512e0373/yt_dlp/extractor/twitter.py#L1150-L1199)).
   - Returns single-post text, author info, `mediaDetails`, `quoted_tweet`, **and** expands `parent` one level deep in full — allowing upward conversation ancestor-chain reconstruction in `ceil(N / 2)` unauthenticated calls ([`tamnd/x-cli` `x/thread.go#L11-L99`](https://github.com/tamnd/x-cli/blob/main/x/thread.go#L11-L99)). Truncates/omits long-form `note_tweet` and NSFW content.
3. **Guest Token + 5 Allowlisted GraphQL Queries (`x-guest-token`):**
   - **Activation:** `POST https://api.x.com/1.1/guest/activate.json` with `Authorization: Bearer <WEB_BEARER_TOKEN>` returns `{"guest_token": "<digits>"}` ([`yt-dlp` `twitter.py#L108-L115`](https://github.com/yt-dlp/yt-dlp/blob/da452a569fb3d04091468d920f9b9e68512e0373/yt_dlp/extractor/twitter.py#L108-L115)).
   - **Permitted Guest Operations (`5` total):** `TweetResultByRestId` (single non-NSFW post, `0` replies), `UserByScreenName`, `UserByRestId`, `UserTweets` (chronological paged user posts — whereas `UserTweetsAndReplies` returns an empty timeline for guests), and `AudioSpaceById` ([`tamnd/x-cli` `troubleshooting.md#L10-L50`](https://github.com/tamnd/x-cli/blob/main/docs/content/reference/troubleshooting.md#L10-L50); [`Rettiwt-API` `Groups.ts#L8-L13`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/collections/Groups.ts#L8-L13)).
   - **Strictly Blocked Without `auth_token`:** Full paged thread replies (`TweetDetail` returns `404`), `SearchTimeline`, `HomeTimeline` / `HomeLatestTimeline`, `UserTweetsAndReplies`, `UserMedia`, `Likes`, `Bookmarks`, `List`, and all write mutations.
4. **Stateless Geographic Trends (`api.x.com/1.1/trends/*` — Public Web Bearer Only) & Logged-In `ExplorePage`:**
   - **Per-Location WOEID Trends (Works Logged-Out & Logged-In, Zero Account Mutation):** `GET https://api.x.com/1.1/trends/available.json` (`467` WOEID places; `75 req / 15 min`) and `GET https://api.x.com/1.1/trends/place.json?id=<woeid>` (`1` = Worldwide, `23424977` = US, etc.; ~45–50 trends per location; `180 req / 15 min`) remain live in late 2026 on the public web `Bearer` token alone ([`tamnd/x-cli` `x/trends.go#L16-L105`](https://github.com/tamnd/x-cli/blob/main/x/trends.go#L16-L105); [`ratacat/ratacats-skills` `geography.md#L18-L83`](https://github.com/ratacat/ratacats-skills/blob/main/skills/x-undocumented-api/references/geography.md#L18-L83)). **Do not** send `x-guest-token` on `trends/place.json`, which drops the rate limit 12× from `180/15m` to `15/15m`.
   - **Logged-In Categorized Explore Tabs (`ExplorePage` -> `GenericTimelineById`):** Authenticated sessions also access categorized Explore tabs (`for_you`, `trending`, `news`, `sports`, `entertainment`) via GraphQL `ExplorePage` and `GenericTimelineById` (requiring `=`-padded base64 `timelineId`s as of Nov 2026; [`twscrape` `api.py#L669-L695`](https://github.com/vladkens/twscrape/blob/main/twscrape/api.py#L669-L695); [`ratacat` `trends-and-explore.md#L117-L160`](https://github.com/ratacat/ratacats-skills/blob/main/skills/x-undocumented-api/references/trends-and-explore.md#L117-L160)). Per-request location overrides do **not** work on `ExplorePage` or `/i/api/2/guide.json`; X's web UI mutates account-wide Explore location via `POST /i/api/2/guide/set_explore_settings.json` (`trends-and-explore.md#L280-L313`).
5. **Public oEmbed Endpoint (`https://publish.x.com/oembed`):**
   - Unauthenticated (`?url=...&omit_script=true`), returning only `author_name`, `author_url`, and static `<blockquote>` `html` without media URLs, timestamps, metrics, or replies.

---

### 2.3 `x-client-transaction-id` Request Signing & Pure-Rust Implementation

X's web client attaches an `x-client-transaction-id` header to `/i/api/...` requests. All major non-browser clients (`twikit`, `gallery-dl`, `Rettiwt-API`, `twscrape`) implement the algorithm reverse-engineered in [`iSarabjitDhiman/XClientTransaction`](https://github.com/iSarabjitDhiman/XClientTransaction/blob/f33670478bf799c2c10b33894c97347ccb9904a1/x_client_transaction/transaction.py#L17-L148) and refined in [`gallery-dl` `twitter_transaction_id.py`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/utils/twitter_transaction_id.py#L28-L250) and [`twscrape` `xclid.py`](https://github.com/vladkens/twscrape/blob/840a475944e19d3bfccff1d4a5ec0e3a723b0c61/twscrape/xclid.py#L59-L360).

#### Step-by-Step Algorithm (Zero JS Engine Required)

1. **Bootstrap Session Keys (Cached ~3 hours; [`gallery-dl` `twitter.py#L1888`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/utils/twitter_transaction_id.py#L37-L63)):**
   - **Fetch X Web HTML:** `GET https://x.com/` (or `https://x.com/i/jf/` in [`Rettiwt-API` `FetcherService.ts#L125`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/services/public/FetcherService.ts#L125)). If the response contains a `/x/migrate?tok=...` meta-refresh/redirect or `<form action="https://x.com/x/migrate" method="POST">`, follow it to obtain the final app shell HTML ([`XClientTransaction` `utils.py#L39-L94`](https://github.com/iSarabjitDhiman/XClientTransaction/blob/f33670478bf799c2c10b33894c97347ccb9904a1/x_client_transaction/utils.py#L39-L94)).
   - **Site Verification Key (`key_bytes`):** Extract `<meta name="twitter-site-verification" content="...">` and Base64-decode its `content` attribute into a 48-byte array `key_bytes: Vec<u8>` ([`gallery-dl` `twitter_transaction_id.py#L60-L68`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/utils/twitter_transaction_id.py#L60-L68)).
   - **4 SVG Loading Keyframes:** Extract the 4 inline `<svg id="loading-x-anim-0">...<svg id="loading-x-anim-3">` elements from the HTML, select `frames[usize::from(key_bytes[5] % 4)]`, take the second `<path d="...">` string starting at char offset `9`, split on `'C'`, and parse non-digit-separated integers into a 2D array `arr: Vec<Vec<i32>>` ([`gallery-dl` `twitter_transaction_id.py#L77-L101`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/utils/twitter_transaction_id.py#L77-L101)).
   - **Byte Indices (`row_index` & `key_bytes_indices`) — Important Late-2026 Bundle Split:**
     - **Legacy `responsive-web` Webpack Build:** HTML maps `"ondemand.s"` chunk ID to a hex hash (7 hex chars before `2026-08-24`, 16 hex chars since `2026-08-24`) fetched at `https://abs.twimg.com/responsive-web/client-web/ondemand.s.<hash>a.js` ([`twscrape` `xclid.py#L88-L104`](https://github.com/vladkens/twscrape/blob/840a475944e19d3bfccff1d4a5ec0e3a723b0c61/twscrape/xclid.py#L88-L104)).
     - **October 2026 `x-web` Vite Build:** Profile and `/home` pages now serve Vite modules under `https://abs.twimg.com/x-web/.../*.js`, where the signing module is imported up to 2 hops deep as `sign.o-*.js` or `import("...js").then(m => m.default())`, whereas unported routes like `https://x.com/i/embed` and `https://x.com/i/jf/` still serve the `responsive-web` HTML directly ([`twscrape` `update-gql-ops.py#L44-L47`](https://github.com/vladkens/twscrape/blob/840a475944e19d3bfccff1d4a5ec0e3a723b0c61/scripts/update-gql-ops.py#L44-L47); [`twscrape` `xclid.py#L261-L360`](https://github.com/vladkens/twscrape/blob/840a475944e19d3bfccff1d4a5ec0e3a723b0c61/twscrape/xclid.py#L261-L360)).
     - In both builds, regex `\(\w\[(\d{1,2})\],\s*16\)` extracts 4 integers: `indices[0]` is `row_index`, and `indices[1..]` are `key_bytes_indices` ([`gallery-dl` `twitter_transaction_id.py#L70-L76`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/utils/twitter_transaction_id.py#L70-L76)).
   - **Compute `animation_key`:**
     - `frame_row = &arr[usize::from(key_bytes[row_index] % 16)]`
     - `frame_time = round_js(product(key_bytes[i] % 16 for i in key_bytes_indices) / 10.0) * 10.0`, `target_time = frame_time / 4096.0`.
     - Evaluate 1D cubic Bézier curve (`3a(1-m)^2 m + 3b(1-m)m^2 + m^3` via binary search to `1e-5` tolerance) on `frame_row[7..]`, linearly interpolate RGB colors `frame_row[0..3] -> frame_row[3..6]` and rotation `0.0 -> floor(frame_row[6] * 300.0 / 255.0 + 60.0)` degrees, compute 2D matrix `[cos(r), -sin(r), sin(r), cos(r)]`, format rounded RGB + base-16 float matrix values + `"00"`, and strip `'.'` and `'-'` ([`gallery-dl` `twitter_transaction_id.py#L81-L130`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/utils/twitter_transaction_id.py#L81-L130)).
2. **Per-Request Token Generation (`generate_transaction_id(method, path)`):**
   - `method` is uppercase HTTP verb (`"GET"` or `"POST"`), `path` is URL path without query string (e.g. `"/i/api/graphql/SiM_cAu83R0wnrpmKQQSEw/CreateTweet"`).
   - `now: u32 = (unix_epoch_secs - 1_682_924_400) as u32` (seconds since `2023-05-01T07:00:00Z`), encoded as 4 little-endian bytes `time_bytes = now.to_le_bytes()`.
   - Compute `hash = Sha256::digest(format!("{method}!{path}!{now}obfiowerehiring{animation_key}").as_bytes())` and take the first 16 bytes `hash[..16]`.
   - Concatenate `raw = [key_bytes (48B), time_bytes (4B), hash[..16] (16B), 3u8 (1B)]` (69 bytes), choose a random mask byte `mask: u8`, prepend `mask` followed by `raw.iter().map(|b| b ^ mask)` (70 bytes total), and Base64-encode without `'='` padding ([`XClientTransaction` `transaction.py#L128-L148`](https://github.com/iSarabjitDhiman/XClientTransaction/blob/f33670478bf799c2c10b33894c97347ccb9904a1/x_client_transaction/transaction.py#L128-L148); [`gallery-dl` `twitter_transaction_id.py#L131-L155`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/utils/twitter_transaction_id.py#L131-L155)).

**Enforcement & Pure-Rust Fit:**
- `twikit`, `gallery-dl`, `Rettiwt-API`, and `twscrape` attach `x-client-transaction-id` to **all** authenticated GraphQL reads (`SearchTimeline`, `TweetDetail`, `UserTweets`, `HomeTimeline`) and writes (`CreateTweet`, `FavoriteTweet`, etc.) because X progressively enforces it on search, timelines, and mutations (returning empty timelines, `404`, or error `226` when missing or malformed; [`twikit` `client.py#L145-L146`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/client.py#L145-L146), [`gallery-dl` `twitter.py#L1885-L1900`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/utils/twitter_transaction_id.py#L28-L250), [`Rettiwt-API` `FetcherService.ts#L301-L305`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/services/public/FetcherService.ts#L301-L305)).
- The entire algorithm is ~180 lines of pure `f64` math + regex/substring parsing + `sha2::Sha256` (already a workspace dependency in `bough-runtime`) + Base64. It requires **zero** JavaScript runtime, headless browser, or `webkit2gtk`.

---

### 2.4 GraphQL `queryId`, `features`, and `fieldToggles` Lifecycle

Every GraphQL endpoint on X follows `https://x.com/i/api/graphql/<queryId>/<OperationName>`:
- **Read (`query`) operations** use HTTP `GET` with URL-encoded JSON query parameters `?variables={...}&features={...}&fieldToggles={...}` (exception: `HomeTimeline` and `HomeLatestTimeline` accept both `GET` in `gallery-dl` and `POST` JSON in `twikit`; [`gallery-dl` `twitter.py#L1691-L1710`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L1691-L1710), [`twikit` `gql.py#L349-L373`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/gql.py#L349-L373)).
- **Write (`mutation`) operations** use HTTP `POST` with JSON body `{"variables": {...}, "features": {...}, "queryId": "<queryId>"}` ([`twikit` `gql.py#L126-L142`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/gql.py#L126-L142); [`Rettiwt-API` `Tweet.ts#L298-L348`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/requests/Tweet.ts#L298-L348)).

#### Core Operations & Evidence of `queryId` Rotation Across Primary Clients

Notice how `<queryId>` hashes differ across active commits of `gallery-dl`, `twikit`, `Rettiwt-API`, and `nitter` while `<OperationName>` and response envelopes stay stable:

| OperationName | Method | Purpose | Sample `queryId` (`gallery-dl` / `twikit` / `Rettiwt-API`) | Primary Timeline / Result JSON Path |
| :--- | :--- | :--- | :--- | :--- |
| `TweetResultByRestId` | `GET` | Single post lookup (guest or auth) | `qxWQxcMLiTPcavz9Qy5hwQ` / `Xl5pC_lBk_gcO2ItU39DQw` / `aFvUsJm2c-oDkJV75blV6g` | `data.tweetResult.result` |
| `TweetResultsByRestIds` | `GET` | Batch post lookup | `PTN9HhBAlpoCTHfspDgqLA` / `-R17e8UqwApFGdMxa3jASA` | `data.tweetResult` |
| `TweetDetail` | `GET` | Focal post + parent chain + threaded replies | `iFEr5AcP121Og4wx9Yqo3w` / `U0HTv-bAWTBYylwEMT7x5A` / `97JF30KziU00483E_8elBA` | `data.threaded_conversation_with_injections_v2.instructions` |
| `UserByScreenName` | `GET` | Resolve `@handle` -> `rest_id` & profile | `ck5KkZ8t5cOmoLssopN99Q` / `NimuplG1OB7Fd2btCLdBOw` | `data.user.result` |
| `UserByRestId` | `GET` | Profile by numeric `rest_id` | `8r5oa_2vD0WkhIAOkY4TTA` / `tD8zKvQzwY3kdx5yz6YmOw` | `data.user.result` |
| `UserTweets` | `GET` | User profile posts timeline | `E8Wq-_jFSaU7hxVcuOPR9g` / `QWF3SzpHmykQHsQMixG0cg` | `data.user.result.timeline.timeline.instructions` |
| `UserTweetsAndReplies` | `GET` | User posts + replies tab | `-O3QOHrVn1aOm_cF5wyTCQ` / `vMkJyzx1wdmvOeeNG0n6Wg` | `data.user.result.timeline.timeline.instructions` |
| `UserMedia` | `GET` | User media grid tab | `jCRhbOzdgOHp6u9H4g2tEg` / `2tLOJWwGuCTytDrGBg8VwQ` | `data.user.result.timeline.timeline.instructions` |
| `HomeTimeline` | `GET`/`POST` | Algorithmic "For You" feed | `DXmgQYmIft1oLP6vMkJixw` / `-X_hcgQzmHGl29-UXxz4sw` | `data.home.home_timeline_urt.instructions` |
| `HomeLatestTimeline` | `GET`/`POST` | Chronological "Following" feed | `SFxmNKWfN9ySJcXG_tjX8g` / `U0cdisy7QFIoTfu3-Okw0A` | `data.home.home_timeline_urt.instructions` |
| `SearchTimeline` | `GET` | Search (`product`: `"Top"`, `"Latest"`, `"People"`, `"Media"`) | `4fpceYZ6-YQCx_JSl_Cn_A` / `flaR-PUMshxFWZWPNpq4zA` | `data.search_by_raw_query.search_timeline.timeline.instructions` |
| `Bookmarks` | `GET` | Saved bookmarks timeline | `pLtjrO4ubNh996M_Cubwsg` / `qToeLeMs43Q8cr7tRYXmaQ` | `data.bookmark_timeline_v2.timeline.instructions` |
| `CreateTweet` | `POST` | Publish post, reply, or quote (<= 280 chars) | `SiM_cAu83R0wnrpmKQQSEw` / `Uf3io9zVp1DsYxrmL5FJ7g` | `data.create_tweet.tweet_results.result` |
| `CreateNoteTweet` | `POST` | Publish long-form post (> 280 chars, Premium) | `iCUB42lIfXf9qPKctjE5rQ` / `_eeuQKX1-VyRP_ROM-GN7g` | `data.notetweet_create.tweet_results.result` |
| `DeleteTweet` | `POST` | Delete own post | `VaenaVgh5q5ih7kvyVjgtg` | `data.delete_tweet` |
| `FavoriteTweet` / `UnfavoriteTweet` | `POST` | Like / Unlike post | `lI07N6Otwv1PhnEgXILM7A` / `ZYKSe-w7KEslx3JhSIk5LA` | `data.favorite_tweet` / `data.unfavorite_tweet` |
| `CreateRetweet` / `DeleteRetweet` | `POST` | Repost / Undo repost | `ojPdsZsimiJrUGLR1sjUtA` / `iQtK4dl5hBmXewYZuEOKVw` | `data.create_retweet` / `data.unretweet` |
| `CreateBookmark` / `DeleteBookmark` | `POST` | Bookmark / Remove bookmark | `aoDbu3RHznuiSkQ9aNM67Q` / `Wlmlj2-xzyS1GN3a6cj-mQ` | `data.tweet_bookmark_put` / `data.tweet_bookmark_delete` |

*(Sources: [`gallery-dl` `twitter.py#L1453-L1838`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L1453-L1838); [`twikit` `gql.py#L29-L410`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/gql.py#L29-L410); [`Rettiwt-API` `Tweet.ts#L19-L380`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/requests/Tweet.ts#L19-L380); [`nitter` `consts.nim#L15-L49`](https://github.com/zedeus/nitter/blob/145ca9eb68d195a74598ae39a4d6da002b252c38/src/consts.nim#L15-L49))*

#### How Clients Maintain `queryId` & `features` Without Breaking

When X adds a mandatory boolean to `features` (e.g., `responsive_web_grok_image_annotation_enabled`) or retires an old `queryId`, requests return HTTP `400` (`"The following features cannot be null: ..."`) or HTTP `404`. Primary OSS clients use two complementary mechanisms:
1. **Compiled Baseline Table + Self-Healing Error Parser:** Ship a known-good `(queryId, features, fieldToggles)` map; if X returns `"The following features cannot be null: foo, bar"`, dynamically insert `false` for missing feature keys or trigger a bundle refresh.
2. **Runtime JS Bundle Scraping (Zero-Update Self-Healing):** Both [`twitter-api-client` `scripts/update.py#L220-L245`](https://github.com/trevorhobenshield/twitter-api-client/blob/c150f1a3492ce3db15b954f2bc18b4976500a73b/scripts/update.py#L220-L245) and [`twscrape` `scripts/update-gql-ops.py#L41-L250`](https://github.com/vladkens/twscrape/blob/840a475944e19d3bfccff1d4a5ec0e3a723b0c61/scripts/update-gql-ops.py#L41-L250) extract live operation descriptors directly from X's JS bundles (`main.*.js` and lazy chunks on `https://x.com/i/embed` / `https://x.com/home`) using two regexes:
   - Legacy `responsive-web` webpack descriptors (which include exact required `featureSwitches` and `fieldToggles` arrays!):
     `\{[^{}]*queryId:\s?"([^"]+)",\s*operationName:\s?"([^"]+)",\s*operationType:\s?"([^"]+)",\s*metadata:\s?\{\s*featureSwitches:\s?\[(.*?)\],\s*fieldToggles:\s?\[(.*?)\]\s*\}\s*\}`
   - New `x-web` Relay descriptors:
     `params:\{id:[`"]([^`"]+)[`"].+?name:[`"]([^`"]+)[`"].+?operationKind:[`"]`
   - Default boolean values for every `featureSwitch` are embedded in `window.__INITIAL_STATE__.featureSwitch.defaultConfig` inside X's initial HTML ([`twitter-api-client` `scripts/update.py#L236-L243`](https://github.com/trevorhobenshield/twitter-api-client/blob/c150f1a3492ce3db15b954f2bc18b4976500a73b/scripts/update.py#L236-L243)). Caching this parsed map in `<plugin_data_dir>/graphql_ops_cache.json` lets `bough-plugin-x` self-heal across X web deployments without recompiling `bough`.

#### URT Response Parsing Quirks

All GraphQL timelines (`TweetDetail`, `HomeTimeline`, `UserTweets`, `SearchTimeline`) return Unified Rich Timeline (`URT`) instructions ([`gallery-dl` `twitter.py#L2098-L2328`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L2098-L2328)):
- **Instructions:** `TimelineAddEntries` (`entries` array), `TimelineAddToModule` (`moduleItems` for nested reply chains in `conversationthread-*`), `TimelinePinEntry` (pinned profile post), and `TimelineReplaceEntry` (updated `cursor-bottom-*` / `cursor-top-*` cursors).
- **Result Polymorphism (`__typename`):** A `tweet_results.result` node can be:
  - `"Tweet"` -> read `.legacy` + `.core.user_results.result` + optional `.note_tweet.note_tweet_results.result.text` (for >280-char posts, where `.legacy.full_text` is truncated!) + optional `.quoted_status_result.result` + optional `.card`.
  - `"TweetWithVisibilityResults"` -> unwrap inner `.tweet` object first ([`yt-dlp` `twitter.py#L1089-L1090`](https://github.com/yt-dlp/yt-dlp/blob/da452a569fb3d04091468d920f9b9e68512e0373/yt_dlp/extractor/twitter.py#L1089-L1090); [`gallery-dl` `twitter.py#L2253-L2254`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L2253-L2254)).
  - `"TweetTombstone"` / `"TweetUnavailable"` -> deleted, age-gated, blocked, or suspended post placeholder ([`gallery-dl` `twitter.py#L2197-L2201`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L2197-L2201)).
- **Show More Replies Cursors:** Inside `TweetDetail`, `conversationthread-*` modules contain inline `TimelineTimelineCursor` items (`cursorType: "ShowMoreThreads"` / `"ShowMoreThreadsPrompt"`) that pass as `variables.cursor` to load collapsed/low-ranked sub-threads.

---

### 2.5 Posting, Interactions & Chunked Media Upload over Cookie Session

#### 1. Chunked Media Upload (`upload.x.com/i/media/upload.json`)

Cookie-authenticated web sessions do **not** use `/2/media/upload`; they use X's internal v1.1 chunked upload endpoint `https://upload.x.com/i/media/upload.json` (or `upload2.json` for Premium long videos > 140s) with standard session cookies + `x-csrf-token` ([`twikit` `v11.py#L20-L22`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/v11.py#L20-L22), [`#L115-L194`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/v11.py#L115-L194); [`twikit` `client.py#L1031-L1074`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/client.py#L1031-L1074); [`Rettiwt-API` `Media.ts#L18-L99`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/requests/Media.ts#L18-L99)):

1. **`INIT`:** `POST https://upload.x.com/i/media/upload.json?command=INIT&total_bytes=<len>&media_type=<mime>&media_category=<cat>`
   - `media_category`: `"tweet_image"` (JPEG, PNG, WebP; up to 5 MiB, max 4 images per post), `"tweet_gif"` (animated GIF up to 15 MiB, max 1 per post — transcoded server-side to looping MP4), or `"tweet_video"` (MP4/MOV up to 512 MiB standard, max 1 per post).
   - Returns `{"media_id": 123..., "media_id_string": "123...", "expires_after_secs": 86400}`.
2. **`APPEND`:** `POST https://upload.x.com/i/media/upload.json?command=APPEND&media_id=<id>&segment_index=<0..N>`
   - Body: `multipart/form-data` with field `media` (`application/octet-stream`), max `8 MiB` (`8 * 1024 * 1024` bytes) per segment ([`twikit` `client.py#L1039`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/client.py#L1039)). Returns HTTP `204 No Content` / `2xx`.
3. **`FINALIZE`:** `POST https://upload.x.com/i/media/upload.json?command=FINALIZE&media_id=<id>`
   - For static `tweet_image`, upload is immediately ready. For `tweet_gif` and `tweet_video`, response includes `processing_info: {"state": "pending" | "in_progress", "check_after_secs": N}`.
4. **`STATUS` (Async Video/GIF Transcode Polling):** `GET https://upload.x.com/i/media/upload.json?command=STATUS&media_id=<id>`
   - Poll after `check_after_secs` until `processing_info.state == "succeeded"` (or abort with `processing_info.error.message` if `"failed"`).
5. **Optional Alt-Text & Sensitive Content Warning:** `POST https://x.com/i/api/1.1/media/metadata/create.json` (or `https://api.x.com/1.1/media/metadata/create.json`) with JSON `{"media_id": "<id>", "alt_text": {"text": "..."}, "sensitive_media_warning": ["adult_content" | "graphic_violence" | "other"]}` ([`Rettiwt-API` `Media.ts#L39-L65`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/requests/Media.ts#L39-L65)).

#### 2. Creating Posts, Replies & Quotes (`CreateTweet`)

`POST https://x.com/i/api/graphql/<queryId>/CreateTweet` ([`twikit` `gql.py#L169-L225`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/gql.py#L169-L225); [`Rettiwt-API` `Tweet.ts#L294-L348`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/requests/Tweet.ts#L294-L348); [`Variables.ts#L9-L62`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/models/params/Variables.ts#L9-L62)):

```json
{
  "queryId": "<CreateTweet_queryId>",
  "variables": {
    "tweet_text": "Hello from bough!",
    "dark_request": false,
    "media": {
      "media_entities": [
        { "media_id": "1860000000000000000", "tagged_users": [] }
      ],
      "possibly_sensitive": false
    },
    "reply": {
      "in_reply_to_tweet_id": "1859999999999999999",
      "exclude_reply_user_ids": []
    },
    "attachment_url": "https://x.com/i/status/1858888888888888888",
    "conversation_control": { "mode": "ByInvitation" },
    "semantic_annotation_ids": []
  },
  "features": { "...": true }
}
```
*(Omit `reply` when posting a root post, `attachment_url` when not quoting, and `conversation_control` when anyone can reply.)*

---

### 2.6 Rate Limits, Anti-Automation Challenges (`226` / `326`) & Behavioral Policy

#### Cookie-Session Rolling 15-Minute Rate Limits

Measured from X's `x-rate-limit-limit`, `x-rate-limit-remaining`, and `x-rate-limit-reset` (Unix epoch seconds) response headers ([`twikit` `ratelimits.md#L1-L74`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/ratelimits.md#L1-L74); [`gallery-dl` `twitter.py#L1911-L1914`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L1911-L1914)):

| Endpoint | Limit / 15 min | Endpoint | Limit / 15 min |
| :--- | :--- | :--- | :--- |
| `HomeTimeline` / `HomeLatestTimeline` | `500` | `UserTweets` / `UserTweetsAndReplies` | `50` |
| `TweetDetail` (thread + replies) | `150` | `SearchTimeline` | `50` |
| `UserByScreenName` | `95` | `Followers` | `50` |
| `UserByRestId` / `UserMedia` / `Likes` / `Bookmarks` | `500` | `notifications/all.json` / `mentions.json` | `180` |

Note that both `gallery-dl` (`remaining < 6`) and `nitter` (`remaining <= 10`) proactively pause before hitting `0` to avoid triggering account flags ([`gallery-dl` `twitter.py#L1911-L1915`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L1911-L1915); [`nitter` `auth.nim#L158-L161`](https://github.com/zedeus/nitter/blob/145ca9eb68d195a74598ae39a4d6da002b252c38/src/auth.nim#L158-L161)).

#### Anti-Automation Error Codes & Mandatory Bough Handling

Note that X GraphQL endpoints frequently return HTTP `200 OK` with an `errors: [{ "code": N, "message": "..." }]` JSON payload ([`twikit` `client.py#L157-L170`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/client.py#L157-L170); [`twikit` `errors.py#L87-L110`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/errors.py#L87-L110); [`Rettiwt-API` `FetcherService.ts#L316-L333`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/services/public/FetcherService.ts#L316-L333)):

- **`32` / `401` (`Could not authenticate you`):** Expired or revoked `auth_token` -> prompt user to re-import browser cookies.
- **`88` / HTTP `429` (`Rate limit exceeded`):** Back off until `x-rate-limit-reset`.
- **`187` (`Status is a duplicate`):** Reject duplicate submission cleanly in composer UI.
- **`226` (`This request looks like it might be automated`):** Triggered primarily on `CreateTweet` / `CreateRetweet` / `friendships/create` when `x-client-transaction-id` is invalid, `User-Agent` mismatches, stale Cloudflare cookies are sent, or writes happen too rapidly.
- **`326` (`To protect our users from spam... Your account is temporarily locked`):** Account gated behind an interactive Arkose Labs (FunCaptcha) challenge at `https://x.com/account/access` ([`twikit` `client.py#L164-L170`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/client.py#L164-L170)).
- **Cloudflare Challenge (`403`/`503` or `/cdn-cgi/challenge-platform/` HTML on `x.com`):** Served when fetching `x.com` HTML for `x-client-transaction-id` from flagged IPs ([`twscrape` `xclid.py#L65-L86`](https://github.com/vladkens/twscrape/blob/840a475944e19d3bfccff1d4a5ec0e3a723b0c61/twscrape/xclid.py#L65-L86)).

> [!CAUTION]
> **Strict Anti-Bot & CAPTCHA Boundary in `bough`:** Although some third-party Python libraries (`twikit/_captcha/capsolver.py`, `twikit/ui_metrics`) integrate paid CAPTCHA-solving services or execute obfuscated `ui_metrics` scripts, `bough` **must never** attempt to solve, automate, click through, or bypass Arkose/FunCaptcha (`326`), Cloudflare Turnstile/interstitials, or programmatic login flows. Following [ADR 0008](../adr/0008-origin-scoped-cookie-store-and-cloudflare-clearance.md):
> 1. Never implement username/password login (`onboarding/task.json`); authenticate exclusively by importing existing cookies from the user's real browser (`twikit/ToProtectYourAccount.md#L7-L25` also warns that programmatic logins are the #1 trigger for account locks).
> 2. On error `326`, `226`, or a Cloudflare challenge, **immediately halt** automated requests for that account/origin, preserve any in-progress post draft locally, and surface an inline recovery banner offering **`🌐 Open x.com in Browser`** (`launch_external_url("https://x.com/account/access")`) and **`📥 Re-Import Cookies from Browser`** once the user resolves any prompt in their normal browser.

---

## 3. Comparison: Official X API v2 (`https://api.x.com/2/*`)

Verified directly against X's live OpenAPI `2.175` specification (`https://api.x.com/2/openapi.json`) and X Developer Terms (`https://developer.x.com/en/developer-terms/agreement-and-policy.html`):

1. **Authentication Models (`components.securitySchemes` in `https://api.x.com/2/openapi.json`):**
   - **`OAuth2UserToken` (OAuth 2.0 Authorization Code Flow with PKCE — RFC 7636):** Native/desktop CLI & GUI apps register as a *Public Client* (no client secret required), authorize via `https://api.x.com/2/oauth2/authorize` (or `https://x.com/i/oauth2/authorize`), and exchange/refresh tokens at `https://api.x.com/2/oauth2/token`.
     - Exact scopes required for full browsing + posting + media: `tweet.read`, `tweet.write`, `users.read`, `like.read`, `like.write`, `bookmark.read`, `bookmark.write`, **`media.write`** (mandatory for `/2/media/upload*` — `tweet.write` alone cannot upload media!), and `offline.access` (issues rotating refresh tokens).
   - **`UserToken` (OAuth 1.0a User Context):** HMAC-SHA1 signed requests with Consumer Key/Secret + Access Token/Secret; still accepted on `/2/tweets` and `/2/media/upload*`.
   - **`BearerToken` (App-Only):** Read-only public endpoints (`GET /2/tweets`, `/2/tweets/search/recent`, `/2/users/by/username/{username}`); rejected on user-context writes and home timelines.
2. **Core v2 Endpoints & Thread Reconstruction Limitation (`paths` in `https://api.x.com/2/openapi.json`):**
   - **Single/Batch Post Lookup:** `GET /2/tweets/{id}` & `GET /2/tweets?ids=...` with `tweet.fields=created_at,conversation_id,referenced_tweets,note_tweet,attachments,public_metrics,entities` and `expansions=author_id,attachments.media_keys,referenced_tweets.id,attachments.poll_ids`.
   - **Thread / Replies Limitation:** Unlike internal GraphQL `TweetDetail` (which returns the full reply tree for a tweet of *any* age in one call), X API v2 has **no** dedicated `/2/tweets/{id}/replies` endpoint. Clients must query `GET /2/tweets/search/recent?query=conversation_id:<root_id>` — which only searches the **last 7 days** unless using `GET /2/tweets/search/all` (full-archive search).
   - **Timelines & Users:** `GET /2/users/me`, `GET /2/users/by/username/{username}`, `GET /2/users/{id}/tweets`, `GET /2/users/{id}/mentions`, and `GET /2/users/{id}/timelines/reverse_chronological` (authenticated user's Following home timeline).
   - **Posting & Native v2 Media Upload:**
     - `POST /2/tweets` (`CreatePostsRequest`: `text`, `reply.in_reply_to_tweet_id`, `quote_tweet_id`, `media.media_ids`, `poll`, `reply_settings`) & `DELETE /2/tweets/{id}` (`100 req / 15 min` per user, `10,000 / 24h` per app).
     - Native v2 upload endpoints (replacing legacy v1.1 `upload.twitter.com/1.1/media/upload.json`): single-shot `POST /2/media/upload` (`tweet_image` JPG/PNG/GIF/WEBP up to 5 MB), or chunked `POST /2/media/upload/initialize` (`total_bytes` up to `17,179,869,184`, `media_type`, `media_category`) -> `POST /2/media/upload/{id}/append` (`segment_index`, up to `8 MB`/segment, `multipart/form-data` or base64 JSON) -> `POST /2/media/upload/{id}/finalize` -> `GET /2/media/upload?command=STATUS&media_id={id}` (`processing_info.state`), plus `POST /2/media/metadata` (`1,875 req / 15 min` per user on chunked endpoints).
3. **Access Model, Pay-Per-Use Pricing & Archiving Policy Conflict:**
   - **Pay-Per-Use Credits:** X deprecated flat self-serve Free/Basic/Pro subscriptions for new developer sign-ups in favor of pre-purchased Developer Console credits (`$0.005` per post read, `$0.001` per owned-resource read, `$0.015` per post created, `$0.20` per post created containing a URL; capped at `3,000,000` post reads/month before Enterprise). A single refresh of a 100-post timeline costs `$0.50` in read credits (`200` refreshes = `$100`).
   - **Developer Policy vs. Offline-First Archiving:** The [X Developer Agreement and Policy](https://developer.x.com/en/developer-terms/agreement-and-policy.html) requires API licensees to keep off-service storage synchronized with X and **delete removed, protected, or modified content within 24 hours** — directly conflicting with `ChanPlugin`'s offline-first "ghost post" (`deleted = Some(1)`) archival model ([`CODING_STANDARDS.md`](../../CODING_STANDARDS.md#L29-L31)).

---

## 4. Media Delivery, Formats & CDN Mechanics (`twimg.com`)

Verified from [`gallery-dl` `twitter.py#L76-L86`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L76-L86), [`#L229-L284`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L229-L284), [`#L1260-L1315`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L1260-L1315), and [`yt-dlp` `twitter.py#L46-L98`](https://github.com/yt-dlp/yt-dlp/blob/da452a569fb3d04091468d920f9b9e68512e0373/yt_dlp/extractor/twitter.py#L46-L98), [`#L1233-L1266`](https://github.com/yt-dlp/yt-dlp/blob/da452a569fb3d04091468d920f9b9e68512e0373/yt_dlp/extractor/twitter.py#L1233-L1266):

1. **Static Images (`https://pbs.twimg.com/media/<media_id>`):**
   - Canonical query format: `https://pbs.twimg.com/media/<id>?format=<jpg|png|webp>&name=<size>` (legacy `media_url_https` values ending in `.jpg`/`.png` rewrite cleanly via `base?format={ext}&name={size}`; [`gallery-dl` `twitter.py#L263-L272`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L263-L272)).
   - Supported `name=` tiers:
     - `thumb`: `150×150` center-cropped square
     - `small`: fits within `680×680` (ideal for `bough` stream thumbnails — preserves true aspect ratio, unlike `thumb`!)
     - `medium`: fits within `1200×1200`
     - `large`: fits within `2048×2048`
     - `4096x4096`: fits within `4096×4096`
     - `orig`: original uploaded resolution (`original_info.width × original_info.height`); fallback chain `orig` -> `4096x4096` -> `large` -> `medium` -> `small` ([`gallery-dl` `twitter.py#L79-L80`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L79-L80)).
   - Profile avatars (`pbs.twimg.com/profile_images/<id>/<hash>_normal.jpg`): replace `_normal.` with `_bigger.` (`73×73`), `_400x400.`, or `.` (original) ([`gallery-dl` `twitter.py#L1267`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L1267)).
2. **Videos (`https://video.twimg.com/ext_tw_video/...` & `amplify_video/...`):**
   - Each video entity provides a static JPEG poster in `media_url_https` (`pbs.twimg.com/ext_tw_video_thumb/...` or `amplify_video_thumb/...`) plus `video_info.variants`:
     - **Progressive MP4 variants** (`content_type: "video/mp4"`): carry an explicit `bitrate` integer and embed pixel dimensions `/<width>x<height>/` in the URL path ([`yt-dlp` `twitter.py#L59-L66`](https://github.com/yt-dlp/yt-dlp/blob/da452a569fb3d04091468d920f9b9e68512e0373/yt_dlp/extractor/twitter.py#L59-L66), [`#L92-L98`](https://github.com/yt-dlp/yt-dlp/blob/da452a569fb3d04091468d920f9b9e68512e0373/yt_dlp/extractor/twitter.py#L92-L98)). Selecting `max(variants, key=bitrate)` yields the highest-resolution standalone `.mp4` file ([`gallery-dl` `twitter.py#L236-L245`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L236-L245)).
     - **HLS Adaptive Master Playlist** (`content_type: "application/x-mpegURL"`, `.m3u8`): includes split video + `hls-Audio-*` streams and sometimes higher resolutions (`1080p+`) than progressive MP4 variants ([`yt-dlp` `twitter.py#L50-L57`](https://github.com/yt-dlp/yt-dlp/blob/da452a569fb3d04091468d920f9b9e68512e0373/yt_dlp/extractor/twitter.py#L50-L57), [`#L1264-L1265`](https://github.com/yt-dlp/yt-dlp/blob/da452a569fb3d04091468d920f9b9e68512e0373/yt_dlp/extractor/twitter.py#L1264-L1265)).
3. **Animated GIFs (`type == "animated_gif"`):**
   - X **never** serves `.gif` bytes on posts; uploaded GIFs are transcoded into silent looping H.264 MP4s at `https://video.twimg.com/tweet_video/<id>.mp4` (`bitrate: 0`) paired with a static JPEG thumbnail at `https://pbs.twimg.com/tweet_video_thumb/<id>.jpg`.
4. **Zero Cookie / Referer Requirement on `twimg.com`:**
   - Neither `pbs.twimg.com` nor `video.twimg.com` requires `auth_token` cookies or `Authorization` headers (even for media attached to protected or NSFW posts, once the CDN URL is obtained via an authenticated GraphQL call). Withholding `x.com` cookies from `twimg.com` prevents session leakage.

---

## 5. Mapping to `bough`'s Existing Architecture & Gap Analysis

### 5.1 Ready-to-Reuse `bough` Primitives

1. **Toolkit-Free `PluginCore` + Dual `PluginView` Crate Layout:**
   - Follow [`crates/bough-plugin-notes/src/lib.rs`](../../crates/bough-plugin-notes/src/lib.rs#L28-L37) and [ADR 0005](../adr/0005-decouple-plugin-core-and-bough-runtime.md): create `crates/bough-plugin-x` (`default = ["iced"]`, optional `"egui"`), keeping `XCore` (`impl PluginCore`), GraphQL/API models, `x-client-transaction-id`, SQLite cache, and CLI subcommands (`bough x import-cookies`, `bough x download`, `bough x post`) 100% GUI-free under `--no-default-features`, and wire feature `"x"` into [`crates/bough/Cargo.toml`](../../crates/bough/Cargo.toml#L7-L29) and [`crates/bough/src/main.rs`](../../crates/bough/src/main.rs#L1-L44).
2. **`SharedCookieStore` & 1-Click Local Browser SQLite Importer (`--from-browser`):**
   - **Audit of [`crates/bough-runtime/src/cookies.rs`](../../crates/bough-runtime/src/cookies.rs#L1465-L1778):**
     - Gecko (`import_gecko_profile`, lines `1496-1581`) queries `SELECT name, value, host, path, expiry, isSecure FROM moz_cookies WHERE ...` (including live WAL snapshots and Firefox 128+ ms timestamps).
     - Chromium (`import_chromium_profile`, lines `1621-1778`) queries `SELECT host_key, name, value, encrypted_value, path, expires_utc, is_secure FROM cookies WHERE ...`, decrypting Linux `v10` (`"peanuts"`) and `v11` (`secret-tool` Safe Storage) AES-128-CBC values and stripping Chromium DB `v24+` 32-byte SHA-256 host digests (lines `1814-1861`).
     - **Crucially, neither query filters out `HttpOnly` or `SameSite` cookies**, AND both derive an OS-coherent matching `User-Agent` from the browser profile (`compatibility.ini` / `Last Version`, lines `1391-1463`)!
     - Therefore, declaring `CookieDomainSpec::new("x.com").with_aliases(["twitter.com"])` on `XCore::cookie_domains()` ([`crates/bough-runtime/src/plugin.rs`](../../crates/bough-runtime/src/plugin.rs#L1597-L1606)) **immediately** gives `bough-plugin-x` 1-click GUI (**Session & Privacy** + plugin settings) and CLI (`bough x import-cookies --from-browser` / `Copy as cURL` / `Cookie-Editor` JSON / Netscape `cookies.txt`) import of `HttpOnly` `auth_token`, `ct0`, `twid`, and `kdt` into `<data_dir>/plugins/x/cookies.json` (`0600` Unix permissions), plus automatic `PrivateTab` RAM-overlay isolation (`clear_private_overlay()` on `AllPrivateClosed`).
3. **URL Routing, Tree Style Tabs, `TabBadge` & Cross-Plugin `UnifiedFeed`:**
   - `XCore::parse_url` ([`crates/bough-runtime/src/plugin.rs`](../../crates/bough-runtime/src/plugin.rs#L1487-L1492)) can claim `x.com`, `twitter.com`, `mobile.x.com`, and common share mirrors (`fxtwitter.com`, `vxtwitter.com`, `fixupx.com`, [`gallery-dl` `twitter.py#L16-L18`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py#L16-L18)) into typed `XRoute` variants (`Home { latest: bool }`, `PostThread { status_id, author_hint }`, `UserProfile { handle, tab }`, `Search { query, product }`, `Bookmarks`, `List { list_id }`).
   - Projecting `FeedItem`s ([`crates/bough-core/src/feed.rs`](../../crates/bough-core/src/feed.rs#L94-L115)) lets users place X user/search/list tabs and 4chan threads inside a single `Container` folder tab and read them chronologically interleaved in `BrowserShell`'s `UnifiedFeed`!
4. **`MediaStore`, `PrivateMediaBytesLoader` & `ExternalMediaPlayer`:**
   - `pbs.twimg.com` JPEG/PNG/WebP images work out-of-the-box with [`MediaStore`](../../crates/bough-runtime/src/media.rs#L168-L180) (`TiledCpu` Catmull-Rom slicing in `bough-iced`, trilinear mipmaps in `bough-egui`, and zero-disk `SharedPrivateBytes` in `PrivateTab`s).
   - Progressive `.mp4` and `.m3u8` HLS streams on `video.twimg.com` (including looping `tweet_video/*.mp4` GIFs) play directly via [`ExternalMediaPlayer`](../../crates/bough-runtime/src/player.rs#L34-L98) (`mpv` / OS player, or `open_ephemeral_media_player` `0700` `tmpfs` staging for downloaded `PrivateTab` videos, lines `178-200`).
5. **`DockablePanel` Composer & Declarative `SettingsSectionSpec`:**
   - Shell-hosted [`PluginPanelAction`](../../crates/bough-runtime/src/plugin.rs#L43-L80) supports both a workspace-pinned `"x_compose"` post composer and tab-scoped `"x_reply"` reply/quote panels with drag-and-drop file attachments (`PluginEvent::FileDropped`, line `484`) and clipboard image paste (`ClipboardReadRequest`, line `752`).
   - Declarative [`SettingsSectionSpec`](../../crates/bough-runtime/src/lib.rs#L72-L77) renders `x:general`, `x:auth`, and `x:storage` across both `bough-iced` and `bough-egui` with zero per-toolkit form code.

---

### 5.2 Architectural Gaps & Concrete Design Recommendations

| # | Gap Identified in Workspace Source | Primary Source Location | Concrete Solution for `bough-plugin-x` |
| :--- | :--- | :--- | :--- |
| **1** | **Cookie Filtering, `ct0` Sync & `host_only` Subdomains (`upload.x.com`):** `CookieStore::cookie_header_for_url` sends *every* matching cookie in the jar (including `cf_clearance` / `__cf_bm` classified as `CookieClass::Access`), and withholds `host_only == true` cookies on `x.com` from `upload.x.com` / `api.x.com` (`req_host == c_dom`). Also, Chromium cookie decryption currently invokes `secret-tool` on Linux only (`#[cfg(not(target_os = "linux"))]` returns `Ok(None)`). | [`crates/bough-core/src/cookie.rs`](../../crates/bough-core/src/cookie.rs#L27-L35), [`#L518-L586`](../../crates/bough-core/src/cookie.rs#L518-L586), [`#L1325-L1326`](../../crates/bough-core/src/cookie.rs#L1325-L1326); [`crates/bough-runtime/src/cookies.rs`](../../crates/bough-runtime/src/cookies.rs#L1863-L1893) | Build X API `Cookie` + `x-csrf-token` headers via a thin `XCookieStore` wrapper over `SharedCookieStore` (mirroring `ChanCookieStore` in [`cookie_store.rs`](../../crates/bough-plugin-chan/src/model/cookie_store.rs#L16-L180)) that: (a) allowlists `{auth_token, ct0, kdt, twid, lang}` on GraphQL/upload calls so stale `cf_clearance` never triggers `226`; (b) normalizes `auth_token`/`ct0` to `host_only = false` on `x.com` so `upload.x.com` and `api.x.com` receive them; (c) updates `ct0` on `Set-Cookie` responses; and (d) documents `Copy as cURL` / `Cookie-Editor` paste or Firefox on macOS/Windows until macOS Keychain / Windows DPAPI providers are added. |
| **2** | **`RateLimiter` Lives in `bough-plugin-chan` & Lacks Per-Endpoint Reset Windows:** `RateLimiter` is currently private to `bough-plugin-chan` and models per-host spacing (`1,050 ms`), whereas X enforces ~20 distinct per-operation 15-minute `x-rate-limit-remaining` / `x-rate-limit-reset` buckets on the *same* `x.com` host. | [`crates/bough-plugin-chan/src/model/api/rate_limiter.rs`](../../crates/bough-plugin-chan/src/model/api/rate_limiter.rs#L24-L104) | Extract the two-lane (`Interactive` vs `Background`) concurrency + spacing primitives into `bough-runtime` (or implement an `XEndpointLimiter` in `bough-plugin-x`) keyed by GraphQL `OperationName` that tracks `x-rate-limit-remaining` and `x-rate-limit-reset` per endpoint and pauses background polling when `remaining <= 5`. |
| **3** | **Multi-Image Grids (2–4 Attachments), Quote Cards & Polls on `UniversalCardSpec`:** `UniversalCardSpec::media` (`CardMediaSpec`) and `UniversalCard` accept a **single** media element, and `VirtualStream::expanded_media` keys by `StreamItemKey<SubKey>` (`item_key: u64`, `sub_key: Option<SubKey>`). X posts can contain **up to 4 photos/videos**, an embedded **Quote Post**, a **Link Card**, or a **Poll**. | [`crates/bough-core/src/universal_card.rs`](../../crates/bough-core/src/universal_card.rs#L360-L421); [`crates/bough-core/src/virtual_stream.rs`](../../crates/bough-core/src/virtual_stream.rs#L31-L52); [`crates/bough-iced/src/universal_card.rs`](../../crates/bough-iced/src/universal_card.rs#L212-L237) | Add a `CardMediaSpec::Grid { count: u8, max_box: f32 }` variant (or pass `CardMediaSpec::Fixed` for 2×2 / 1×2 thumbnail grids) in `bough-core`, use `SubKey` (`struct XSubKey { nested_quote_id: Option<u64>, media_idx: u8 }`) in `VirtualStream<XSubKey>` so clicking attachment `0..3` expands that specific image inline, and render embedded Quote Posts & Polls via `UniversalCard`'s existing `extra_children` slot + `extra_children_height` (the exact mechanism `ChanPlugin` already uses for inline nested replies!). |
| **4** | **X "GIFs" Are Looping H.264 MP4s (`tweet_video/*.mp4`), Not `.gif` Files:** `MediaStore` decodes `.gif` files via `image::codecs::gif::GifDecoder`, which cannot decode H.264 MP4 bytes. | [`crates/bough-runtime/src/media.rs`](../../crates/bough-runtime/src/media.rs#L207-L250) | Phase 1: Render `pbs.twimg.com/tweet_video_thumb/<id>.jpg` inline with a `▶ GIF` badge (just like `ChanPlugin` renders `.webm`/`.mp4` thumbnails) and open `video.twimg.com/tweet_video/<id>.mp4` in `ExternalMediaPlayer` on click. Phase 2 (optional): decode short `tweet_gif` MP4s off-thread into `GifAnimation` frames if inline silent looping is desired. |
| **5** | **Cursor-Based Pagination & 64-bit Snowflake Keys in `VirtualStream`:** X timelines use opaque `cursor-bottom-*` / `cursor-top-*` strings rather than bounded static JSON files, and X Snowflake IDs are 64-bit (`~1.86e18`, safely `< VIRTUAL_STREAM_SENTINEL_START = u64::MAX - 16`, `~1.844e19`). | [`crates/bough-core/src/virtual_stream.rs`](../../crates/bough-core/src/virtual_stream.rs#L19-L27), [`#L248-L264`](../../crates/bough-core/src/virtual_stream.rs#L248-L264) | X Snowflake `u64` IDs fit natively inside `StreamItemKey::new(snowflake_id, sub_key)` without collision! Store `top_cursor: Option<String>` and `bottom_cursor: Option<String>` in `XTabState`; trigger `LoadNextPage` when `VirtualStream` focuses or scrolls within ~10 items of the bottom (plus an explicit `"Load More"` footer card), appending deduplicated items without resetting `scroll_y`. |
| **6** | **Local Storage Policy Mode (Cache vs. Explicit Archive):** Unlike ephemeral 4chan threads that 404 within hours, X Home/Search streams are infinite, and users may want ephemeral read caching for feeds vs. explicit offline SQLite + media archiving for bookmarked/opened threads. | [`CODING_STANDARDS.md`](../../CODING_STANDARDS.md#L29-L33); [`crates/bough-plugin-chan/src/model/db.rs`](../../crates/bough-plugin-chan/src/model/db.rs) | Isolate `<data_dir>/plugins/x/x_archive.db` (WAL mode) with configurable retention: cache viewed threads/profiles offline-first (`posts`, `users`, `media_assets` tables), download `:small` thumbnails automatically (`ArchiveStore` pattern), download `:orig` images and highest-bitrate `.mp4` videos on inline expand or `bough x download <url>`, and bypass all disk/SQLite writes when `is_private == true`. |

---

## 6. Primary Sources Consulted

### Official X Specifications & Policies
1. **X API v2 OpenAPI Specification (`v2.175`):** `https://api.x.com/2/openapi.json` — `components.securitySchemes` (`OAuth2UserToken`, `UserToken`, `BearerToken`), `paths["/2/tweets"]`, `paths["/2/tweets/{id}"]`, `paths["/2/tweets/search/recent"]`, `paths["/2/tweets/search/all"]`, `paths["/2/users/{id}/timelines/reverse_chronological"]`, `paths["/2/media/upload"]`, `paths["/2/media/upload/initialize"]`, `paths["/2/media/upload/{id}/append"]`, `paths["/2/media/upload/{id}/finalize"]`, `paths["/2/media/metadata"]`.
2. **X Developer Agreement and Policy:** `https://developer.x.com/en/developer-terms/agreement-and-policy.html` & `https://docs.x.com/developer-terms` — Off-service storage synchronization and 24-hour deletion requirements; pay-per-use credit billing and rate-limit headers (`x-rate-limit-limit`, `x-rate-limit-remaining`, `x-rate-limit-reset`).
3. **X oEmbed Endpoint:** `https://publish.x.com/oembed` (`https://developer.x.com/en/docs/x-for-websites/oembed-api`).
4. **RFC 6265 (HTTP State Management Mechanism)** & **RFC 7636 (Proof Key for Code Exchange by OAuth Public Clients)**.

### Primary Open-Source Client & Extractor Implementations (Commit-Pinned)
5. **`yt-dlp/yt-dlp`** (commit `da452a569fb3d04091468d920f9b9e68512e0373`): [`yt_dlp/extractor/twitter.py`](https://github.com/yt-dlp/yt-dlp/blob/da452a569fb3d04091468d920f9b9e68512e0373/yt_dlp/extractor/twitter.py) — Web bearer token, `OAuth2Session` vs `guest/activate.json`, `TweetResultByRestId`, `cdn.syndication.twimg.com/tweet-result` base-36 token formula, HLS `.m3u8` vs progressive `.mp4` variant extraction.
6. **`mikf/gallery-dl`** (commit `ceeb5bc6a402d3528ec58014ac379e0acfa95f1b`): [`gallery_dl/extractor/twitter.py`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/twitter.py) & [`gallery_dl/extractor/utils/twitter_transaction_id.py`](https://github.com/mikf/gallery-dl/blob/ceeb5bc6a402d3528ec58014ac379e0acfa95f1b/gallery_dl/extractor/utils/twitter_transaction_id.py) — `.x.com` `auth_token`/`ct0` handling, GraphQL pagination (`URT` instructions, tombstones, `note_tweet`, retweets, quotes), `pbs.twimg.com` `orig`/`4096x4096`/`large` fallback chain, and pure-stdlib `x-client-transaction-id` math.
7. **`d60/twikit`** (commit `c3b7220866f8582009fe2d1155b6fe92192a2711`): [`twikit/constants.py`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/constants.py), [`twikit/client/client.py`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/client.py), [`twikit/client/gql.py`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/gql.py), [`twikit/client/v11.py`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/client/v11.py), [`twikit/errors.py`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/twikit/errors.py), [`ratelimits.md`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/ratelimits.md), [`ToProtectYourAccount.md`](https://github.com/d60/twikit/blob/c3b7220866f8582009fe2d1155b6fe92192a2711/ToProtectYourAccount.md) — `CreateTweet`, `CreateNoteTweet`, `DeleteTweet`, `upload.x.com/i/media/upload.json` `INIT`/`APPEND`/`FINALIZE`/`STATUS`, duplicate `ct0` removal, error `326` lock detection, and 15-minute endpoint rate limits.
8. **`Rishikant181/Rettiwt-API`** (commit `a996064a29c01d2c72b2e51faea8744bd3b482f3`): [`src/models/auth/AuthCookie.ts`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/models/auth/AuthCookie.ts), [`src/collections/Groups.ts`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/collections/Groups.ts), [`src/services/public/FetcherService.ts`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/services/public/FetcherService.ts), [`src/requests/Tweet.ts`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/requests/Tweet.ts), [`src/requests/Media.ts`](https://github.com/Rishikant181/Rettiwt-API/blob/a996064a29c01d2c72b2e51faea8744bd3b482f3/src/requests/Media.ts) — Minimal `{kdt, twid, ct0, auth_token}` cookie allowlist, `AllowGuestAuthenticationGroup` vs user-only resources, `/x/migrate` handling, and media metadata creation.
9. **`iSarabjitDhiman/XClientTransaction`** (commit `f33670478bf799c2c10b33894c97347ccb9904a1`): [`x_client_transaction/transaction.py`](https://github.com/iSarabjitDhiman/XClientTransaction/blob/f33670478bf799c2c10b33894c97347ccb9904a1/x_client_transaction/transaction.py), [`cubic_curve.py`](https://github.com/iSarabjitDhiman/XClientTransaction/blob/f33670478bf799c2c10b33894c97347ccb9904a1/x_client_transaction/cubic_curve.py), [`rotation.py`](https://github.com/iSarabjitDhiman/XClientTransaction/blob/f33670478bf799c2c10b33894c97347ccb9904a1/x_client_transaction/rotation.py), [`utils.py`](https://github.com/iSarabjitDhiman/XClientTransaction/blob/f33670478bf799c2c10b33894c97347ccb9904a1/x_client_transaction/utils.py) — Reference `x-client-transaction-id` SVG animation & SHA-256 implementation.
10. **`vladkens/twscrape`** (commit `840a475944e19d3bfccff1d4a5ec0e3a723b0c61`): [`twscrape/xclid.py`](https://github.com/vladkens/twscrape/blob/840a475944e19d3bfccff1d4a5ec0e3a723b0c61/twscrape/xclid.py) & [`scripts/update-gql-ops.py`](https://github.com/vladkens/twscrape/blob/840a475944e19d3bfccff1d4a5ec0e3a723b0c61/scripts/update-gql-ops.py) — August 2026 16-hex chunk hash update and October 2026 `x-web` (Vite `sign.o-*.js`) vs `responsive-web` (`ondemand.s.*.js` on `/i/embed`) bundle discovery.
11. **`trevorhobenshield/twitter-api-client`** (commit `c150f1a3492ce3db15b954f2bc18b4976500a73b`): [`scripts/update.py`](https://github.com/trevorhobenshield/twitter-api-client/blob/c150f1a3492ce3db15b954f2bc18b4976500a73b/scripts/update.py) — Automated `main.*.js` `queryId`/`featureSwitches` and `window.__INITIAL_STATE__` extraction.
12. **`zedeus/nitter`** (commit `145ca9eb68d195a74598ae39a4d6da002b252c38`): [`src/consts.nim`](https://github.com/zedeus/nitter/blob/145ca9eb68d195a74598ae39a4d6da002b252c38/src/consts.nim), [`src/api.nim`](https://github.com/zedeus/nitter/blob/145ca9eb68d195a74598ae39a4d6da002b252c38/src/api.nim), [`src/auth.nim`](https://github.com/zedeus/nitter/blob/145ca9eb68d195a74598ae39a4d6da002b252c38/src/auth.nim) — Session pool rate-limit safety margins (`remaining <= 10`) and GraphQL schema constants.

### Workspace (`bough` & `rschan`) Primary Sources
13. [`AGENTS.md`](../../AGENTS.md), [`CODING_STANDARDS.md`](../../CODING_STANDARDS.md), [`docs/ARCHITECTURE_AND_DATA_MODELS.md`](../ARCHITECTURE_AND_DATA_MODELS.md), [`docs/UI_AND_VIEW_SPECIFICATIONS.md`](../UI_AND_VIEW_SPECIFICATIONS.md), [`docs/adr/0005-decouple-plugin-core-and-bough-runtime.md`](../adr/0005-decouple-plugin-core-and-bough-runtime.md), [`docs/adr/0008-origin-scoped-cookie-store-and-cloudflare-clearance.md`](../adr/0008-origin-scoped-cookie-store-and-cloudflare-clearance.md).
14. `bough-core`: [`cookie.rs`](../../crates/bough-core/src/cookie.rs), [`feed.rs`](../../crates/bough-core/src/feed.rs), [`universal_card.rs`](../../crates/bough-core/src/universal_card.rs), [`virtual_stream.rs`](../../crates/bough-core/src/virtual_stream.rs).
15. `bough-runtime`: [`cookies.rs`](../../crates/bough-runtime/src/cookies.rs), [`media.rs`](../../crates/bough-runtime/src/media.rs), [`player.rs`](../../crates/bough-runtime/src/player.rs), [`plugin.rs`](../../crates/bough-runtime/src/plugin.rs), [`router.rs`](../../crates/bough-runtime/src/router.rs).
16. Frontends & Plugins: [`crates/bough/src/main.rs`](../../crates/bough/src/main.rs), [`crates/bough-iced/src/universal_card.rs`](../../crates/bough-iced/src/universal_card.rs), [`crates/bough-egui/src/universal_card.rs`](../../crates/bough-egui/src/universal_card.rs), [`crates/bough-plugin-notes/src/lib.rs`](../../crates/bough-plugin-notes/src/lib.rs), [`crates/bough-plugin-chan/src/model/cookie_store.rs`](../../crates/bough-plugin-chan/src/model/cookie_store.rs), [`crates/bough-plugin-chan/src/model/api/rate_limiter.rs`](../../crates/bough-plugin-chan/src/model/api/rate_limiter.rs).


---

## 7. Deferred Features (Post-v1 Roadmap)

The following capabilities have been explicitly deferred beyond the initial `crates/bough-plugin-x` (`v1`) scope so v1 stays focused on personal browser-cookie browsing, location trends, single-post/reply/quote publishing with media, and local cache/archiving:

1. **Standalone Single-Plugin Binary (`rsx`) & `rschan` Bundling:** Packaging `XPlugin` as its own standalone `ShellProfile::standalone` binary or bundling `XPlugin` inside the standalone `rschan` binary (`XPlugin` ships in multi-plugin `bough` first).
2. **Official X API v2 (`api.x.com/2/*`) OAuth 2.0 PKCE Backend:** Supporting user-supplied Developer Console Client IDs, PKCE loopback token exchange, and pay-per-use v2 REST endpoints alongside Web Session GraphQL.
3. **Notifications & Mentions Inbox (`x.com/notifications`):** Dedicated notification/mention activity timelines and push/badge polling.
4. **Direct Messages (`x.com/messages`):** 1:1 and group DM inbox, encrypted DM key management, and message sending.
5. **Audio Spaces & Communities (`x.com/i/spaces/*`, `x.com/i/communities/*`):** Live/recorded audio Space playback and X Communities browsing/posting.
6. **Multi-Post Thread Composer Chains:** Composing and publishing a linked chain of multiple self-reply `XPost`s in a single batch submission.
7. **Interactive Poll Creation & Voting:** Creating new polls in `XDraft` and casting votes on live polls (`v1` renders existing poll choices and vote counts read-only).
8. **Scheduled Posts:** Scheduling `XDraft`s for future publication timestamps.
9. **Social Graph & Moderation Mutations:** Following/unfollowing, muting, blocking, managing Lists membership, and editing profile bio/avatar from inside `bough`.
10. **Headless / Offscreen `XCard` Screenshot Capture (`bough x screenshot`):** Offscreen `tiny-skia` (`bough-iced`) and headless `egui-wgpu` (`bough-egui`) rendering of single `XPost`s, selections, or `ConversationThread`s without window chrome.
11. **Inline Autoplay Decoding for Looping MP4 `animated_gif`s:** Decoding `video.twimg.com/tweet_video/*.mp4` H.264 streams into inline silent-looping GPU frames (`v1` displays the static poster with a `▶ GIF` badge and opens in `ExternalMediaPlayer` on activation, matching `ChanPlugin` video cards).
12. **Native macOS Keychain & Windows DPAPI Chromium Cookie Decryption:** Extending `bough-runtime`'s local Chromium SQLite importer beyond Linux `secret-tool` (`v10`/`v11`); macOS/Windows Chromium users use Firefox import or `Copy as cURL` / `Cookie-Editor` / `cookies.txt` import in `v1`.
13. **In-App Multi-Account Session Switcher:** Storing and switching across multiple personal X `CookieStore` profiles simultaneously inside a single `bough` instance (`v1` binds one active personal X session per `bough` profile).
14. **Server-Side Explore Settings Mutation & AI Story Summary Views:** Mutating global X account Explore location via `set_explore_settings.json` (`v1` selects `WOEID` locations client-side per tab + default setting without mutating account state) and rendering dedicated Grok/AI Story summary timelines (`AiTrendByRestId` / `TrendHistory`).

