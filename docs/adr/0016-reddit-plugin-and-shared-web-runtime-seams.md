# Target Public Reddit JSON + `CookieStore` & Promote Shared Web-Plugin Seams in `scry-core` / `scry-runtime`

`RedditPlugin` (`crates/scry-plugin-reddit`) fetches Reddit (`reddit.com` / `redd.it`) listings, comment trees, user profiles, and search results via Reddit's public `.json?raw_json=1` endpoints paced through `EndpointRateLimiter`, with optional browser-session cookies imported into its isolated `SharedCookieStore` and `AuthRecoveryBanner` recovery on `401`/`403`/`429` — rather than requiring users to register OAuth application credentials. Concurrently, duplicated web-plugin infrastructure across `ChanPlugin` and `XPlugin` is promoted into `scry-core` and `scry-runtime` so all three web plugins share a single implementation.

## Considered Options

- **Public `.json?raw_json=1` + optional `SharedCookieStore` + shared `scry-runtime`/`scry-core` seams (chosen)**: Works out of the box with zero OAuth app registration, supports private/quarantined/NSFW/personalized feeds when session cookies are imported, and eliminates 3-way duplication across `ChanPlugin`, `XPlugin`, and `RedditPlugin` by promoting:
  - `scry-runtime::http` (shared `reqwest::Client` construction, HTTP tracing, Cloudflare/bot challenge HTML detection, `429`/`503` `Retry-After` → `EndpointRateLimiter::record_backoff`, and `401`/`403`/`429`/`503` → `AuthRecoveryState` classification),
  - `scry-runtime::sqlite` (shared WAL + `synchronous=NORMAL` + `foreign_keys=ON` + `busy_timeout` + `0600` opener and shared `RetentionPolicy`),
  - `scry-runtime::timestamp::is_cache_stale`,
  - `scry-core::rich_text::{decode_html_entities, parse_markdown_spans}`.
- **Official Reddit OAuth API (`oauth.reddit.com`)**: Higher authenticated rate limits, but forces every desktop user to register a Reddit developer app and manage client IDs/secrets before viewing even public subreddits.
- **Keep HTTP, SQLite, entity decoding, and Markdown parsing private inside each plugin**: Faster initial scaffolding, but triples maintenance of challenge detection, rate-limit backoff, `0600` SQLite hygiene, and text parsing across `ChanPlugin`, `XPlugin`, and `RedditPlugin`.

## Consequences

- **Zero Challenge Bypass & `PrivateTab` Isolation**: `RedditPlugin` never implements programmatic username/password login or anti-bot bypass; `PrivateTab`s withhold `AccountCookie`s by default, and `401`/`403`/`429`/challenge responses halt retries cleanly and surface `AuthRecoveryBanner`.
- **Uniform Archive Vocabulary**: Both `XPlugin` and `RedditPlugin` standardize user-facing and glossary terminology on `Archive` / `Archived` (`ThreadArchive`) rather than `Pin` / `Pinned`, while preserving backwards compatibility with existing on-disk X SQLite/JSON schemas.
- **Reusable Core Primitives**: `parse_markdown_spans` in `scry-core::rich_text` is parameterized by a link-resolver callback so `RedditPlugin` maps `r/<sub>` and `u/<user>` to internal `RedditRoute`s while `NotesPlugin` and future plugins can reuse the same parser.
