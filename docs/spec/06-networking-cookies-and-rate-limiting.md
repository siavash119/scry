# 06 — Networking, Shared Cookie Store, Auth Recovery & Rate Limiting

## 1. `SharedCookieStore` (RFC 6265 + Private Overlay)

Each network plugin with authentication or anti-bot clearance (`chan`, `x`, `reddit`) owns a `SharedCookieStore` persisted at `<data_dir>/plugins/<id>/cookies.json` with mode **`0600`**.

### Data Model
```json
{
  "origins": {
    "x.com": {
      "domain_key": "x.com",
      "cookies": {
        "auth_token": {
          "name": "auth_token",
          "value": "...",
          "domain": ".x.com",
          "host_only": false,
          "path": "/",
          "secure": true,
          "expires_at": 1800000000,
          "class": "account",
          "class_overridden": false
        }
      },
      "user_agent": "Mozilla/5.0 ...",
      "ua_verified": true
    }
  },
  "metadata": {}
}
```

### Cookie Classification & Privacy Separation
Every `StoredCookie` has a `class`:
- **`"access"`:** Anti-bot / interstitial / region clearance cookies (e.g., `cf_clearance`, `__cf_bm`, `edgebucket`, `over18`, `4chan_pass` when classified as access, `guest_id`, `gt`).
- **`"account"`:** Personal login / session / CSRF cookies (e.g., `auth_token`, `ct0`, `reddit_session`, `token_v2`).

### Request Cookie Selection Rules
1. **Standard RFC 6265 Matching:**
   - Domain match: Exact match if `host_only == true`; otherwise domain-suffix match (`.example.com` matches `example.com` and `sub.example.com`).
   - Path match: Request path equals `cookie.path` or starts with `cookie.path` followed by `/`.
   - `secure == true` cookies **MUST** only be sent over `https://`.
   - Expired cookies (`expires_at <= now_unix`) **MUST NOT** be sent.
2. **Domain Aliases (`CookieDomainSpec`):** Plugins may register alias domains (e.g., `4chan.org` ↔ `4channel.org`, `4cdn.org`; `x.com` ↔ `twitter.com`; `reddit.com` ↔ `old.reddit.com`, `www.reddit.com`, `sh.reddit.com`).
3. **Private Tab Isolation:**
   - `SharedCookieStore` maintains an in-memory `private_overlay` and `private_user_agents` map that are **NEVER** serialized to `cookies.json`.
   - For requests from a `PrivateTab`:
     - Cookies set via `Set-Cookie` are written **only** into `private_overlay`.
     - Outbound requests include `private_overlay` + `"access"`-class persistent cookies.
     - Persistent `"account"`-class cookies are **EXCLUDED** unless `use_account_cookies_in_private_tabs == true`.
   - On `AllPrivateClosed`, `private_overlay` and `private_user_agents` are immediately cleared.

### Browser Cookie Import (`CookieImportSource`)
Supports importing cookies (and matching browser User-Agent where available) across Linux, macOS, and Windows:
- **Gecko (SQLite `cookies.sqlite`):** Firefox, LibreWolf, Zen Browser.
- **Chromium (SQLite `Cookies` with OS keyring / Keychain / DPAPI decryption):** Chrome, Microsoft Edge, Brave, Chromium, Vivaldi.
  - Linux `v10` uses `PBKDF2-HMAC-SHA1("peanuts", "saltysalt", 1, 16)`; Linux `v11` looks up the Safe Storage secret via desktop keyring (`secret-tool`, falling back to `kwallet-query` on KDE, 1 iteration).
  - macOS `v10` lazily looks up the browser's Safe Storage secret in macOS Keychain (cached per browser) and decrypts with `PBKDF2-HMAC-SHA1(secret, "saltysalt", 1003, 16)` (falling back to `"peanuts"` @ 1003 iterations for `--use-mock-keychain`).
  - Windows `v10`/`v11` reads `Local State` (`os_crypt.encrypted_key`), decrypts the 32-byte key via Windows DPAPI (`CryptUnprotectData`), and decrypts cookie values with AES-256-GCM; Chrome 127+ `v20` App-Bound Encryption is intentionally never bypassed via process injection and instead surfaces an actionable diagnostic pointing to Firefox/LibreWolf/Zen, Cookie-Editor, clipboard paste, or file import.
  - Linux, macOS, and Windows all strip the 32-byte SHA-256 host digest when `meta.version >= 24`.
- **Safari (`Cookies.binarycookies`, macOS):** Built-in parser for Safari's `cook` binary cookie store (`~/Library/Containers/com.apple.Safari/Data/Library/Cookies/Cookies.binarycookies` and legacy `~/Library/Cookies/Cookies.binarycookies`); surfaces an actionable Full Disk Access diagnostic when macOS TCC returns permission denied (`EACCES`/`EPERM`).
- **Import Safety Invariant:** Before opening a live browser's SQLite file, copy `cookies.sqlite` / `Cookies` (and `-wal`/`-shm` if present) into a temporary `0700` working directory with `0600` file permissions so the running browser's DB is never locked or mutated; delete the temp directory immediately after import.
- Also supports manual paste of `Cookie:` headers or Netscape `cookies.txt` format.

---

## 2. `AuthRecoveryState` & Challenge Handling

When an upstream server returns an authentication or anti-bot challenge (`HTTP 401`, `HTTP 403` with Cloudflare/Turnstile/interstitial markers, `HTTP 429` account-rate-limit, or expired session token), the plugin transitions the tab's `AuthRecoveryState` to `NeedsRecovery`:

### State Fields
- `kind`: `"CookieExpired" | "CloudflareChallenge" | "LoginRequired" | "UserAgentMismatch"`
- `domain_key`: `string`
- `message`: `string` (human-readable actionable explanation)
- `challenge_url`: `string | null` (URL to open in an external browser if manual clearance is required)
- `can_import_from_browser`: `boolean`

### UI Contract (`AuthRecoveryBanner`)
- Displays a non-blocking banner at the top of the affected tab with one-click actions:
  1. **Import Cookies from Browser** (re-imports using configured `cookie_import_source` and retries the failed request).
  2. **Open in External Browser** (opens `challenge_url` so the user can solve any human challenge manually, then re-import).
  3. **Paste Cookie Header / Settings** (jumps to the plugin's cookie settings).
- **Anti-bot compliance:** Scry **MUST NEVER** attempt to programmatically solve or bypass CAPTCHA/Turnstile/proof-of-work challenges on behalf of the user; human verification is always delegated to the user via the interactive UI (e.g., 4chan T-Captcha widget) or external browser cookie import.

---

## 3. `EndpointRateLimiter`

All outbound HTTP requests pass through a shared, async `EndpointRateLimiter` to protect upstream endpoints, prevent request storms across multi-tab containers, and prioritize interactive user actions.

### Priority Lanes
- **`Interactive`:** User-triggered navigation, manual Refresh (`r`), posting, media lightbox/expansion, and leading visible-window thumbnail hydration (e.g. X's first `12` attachments in stream order). Always dequeued strictly before `Background`.
- **`Background`:** Auto-refresh timers, rolling cache prefetch, thumbnail preloads, background archive catchup.
- **Starvation / Reserve Guard:** `background_floor = 5` — background requests yield when fewer than 5 interactive tokens/slots remain available in a bucket.

### Bucket Resolution & Concurrency
- Bucket keys use colon-delimited hierarchical prefixes (e.g., `"4chan:api"`, `"4chan:media"`, `"x:graphql:HomeTimeline"`, `"reddit:html"`, `"rss:feed"`).
- Lookup matches the longest configured colon-prefix bucket, falling back to a default per-host bucket.
- Media concurrency: `default_media_max_concurrent = 6` (`32` when rate-limiting is explicitly bypassed for local/sandbox mock servers), with per-origin overrides (`media_concurrency_overrides`, e.g. X `"twimg": 16` for HTTP/2 CDN multiplexing).

### Backoff & `Retry-After`
On `HTTP 429` or `HTTP 503`:
1. If a `Retry-After` header is present:
   - Parse either integer seconds or HTTP `IMF-fixdate` timestamp.
   - Clamp maximum wait to **`120 seconds`**.
   - If `Retry-After: 0`, enforce a minimum **`50 ms`** floor.
2. If no `Retry-After` header is present:
   - Exponential backoff: `500 ms * 2^(attempt - 1)`, capped at **`30 seconds`**.
3. The bucket's `cooldown_until` timestamp is updated globally so all concurrent callers targeting the same bucket respect the backoff.

### In-Flight Request Coalescing & Mid-Flight Promotion
- Identical concurrent `GET` requests (same canonical URL + cookie scope) are coalesced onto a single in-flight network request; all waiters receive a clone of the result.
- If a `Background` request is currently queued or in-flight and an `Interactive` request arrives for the same key, the coalesced entry is **promoted mid-flight** to `Interactive` priority.
