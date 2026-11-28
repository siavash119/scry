# Target X Web-Session GraphQL & Cookie Import Over Official X API v2 in `XPlugin`

`XPlugin` (`crates/bough-plugin-x`) authenticates and communicates with X (`x.com`) exclusively via X's first-party Responsive Web GraphQL endpoints (`/i/api/graphql/...`) and chunked media upload endpoint (`upload.x.com/i/media/upload.json`) backed by personal browser-session `AccountCookie`s (`auth_token`, `ct0`) imported into `XPlugin`'s isolated `CookieStore` (with unauthenticated guest/syndication fallback for logged-out tabs and `PrivateTab`s), rather than Official X API v2 (`api.x.com/2/*`) with OAuth 2.0 PKCE.

## Considered Options

- **First-party Web-Session GraphQL + `CookieStore` browser import (chosen)**: Zero developer-portal setup, `$0` per-read/per-write user cost, full conversation-reply history regardless of post age, and unrestricted user-local `PinnedArchive` retention, at the cost of maintaining pure-Rust `x-client-transaction-id` request signing and self-healing GraphQL `queryId` / `features` bundle discovery.
- **Official X API v2 (`api.x.com/2/*`) with OAuth 2.0 PKCE**: Versioned OpenAPI schema, but requires every user to create and fund a pay-per-use X Developer Console app (`$0.005`/post read, `$0.015`–`$0.20`/post write), restricts standard `conversation_id:` reply search to 7 days, and contractually prohibits retaining deleted or protected posts past 24 hours.
- **Dual backend (Web-Session GraphQL + Official API v2)**: Doubles protocol, pagination, rate-limit, and error-handling maintenance for minimal benefit to personal desktop users.

## Consequences

- **Cookie Hygiene & `PrivateTab` Boundary**: `XPlugin` allowlists X session cookies (`auth_token`, `ct0`, `kdt`, `twid`, `lang`) and mirrors `ct0` rotations to `x-csrf-token` while withholding stale gateway cookies (`cf_clearance`) on GraphQL/upload mutations to avoid automation error `226`; `PrivateTab`s withhold `AccountCookie`s by default and fall back to unauthenticated guest/syndication reads.
- **Self-Healing Bundle Metadata, Zero Challenge Bypass**: `XPlugin` pairs compiled baseline GraphQL `queryId`/`features` definitions with on-error bundle refresh into its plugin data directory, never implements programmatic username/password login, and halts automated retries immediately on anti-bot/challenge responses (`226`, `326`, Cloudflare) while preserving `XDraft` state and surfacing `AuthRecoveryBanner`.
