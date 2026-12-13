# ADR-0020: Deepen HTTP, `TabToast`, `ToolbarSpec`, Media Hydration, and `UniversalCard` Seams

- **Status:** Accepted
- **Date:** 2026-12-13
- **Related ADRs:** [0004](0004-virtual-stream-and-universal-card.md), [0006](0006-idiomatic-egui-frontend-for-side-by-side-evaluation.md), [0010](0010-deepen-shell-core-chan-repository-and-session-revisions.md), [0014](0014-byte-budgeted-media-residency-and-zero-copy-slices.md), [0015](0015-promote-shared-stream-screenshot-cookie-and-runtime-seams.md), [0016](0016-reddit-plugin-and-shared-web-runtime-seams.md)

---

## Context

Recent 40-commit hot-spot analysis across the 12-crate workspace surfaced five recurring architectural friction points where shallow seams forced duplicated invariants across plugins and across the `iced` and `egui` frontends:

1. **`scry-runtime::http` was a helper-only module**, omitting `reqwest`, which forced 7 raw `reqwest::Client::builder()` sites and 44 manual `log_http_*` calls across `Chan`, `X`, `Reddit`, and `RSS` (causing UA-less `UnexpectedEof` regressions in Extra Flags and soundpost clients).
2. **Per-tab toast notifications crossed `ShellCore` as untyped strings** and were reverse-mirrored back into plugins via `on_screenshot_status_changed`, forcing both `scry-iced` and `scry-egui` `chrome_view.rs` to duplicate a 10-branch `starts_with(...)` tone/icon classifier and forcing plugins to maintain redundant `screenshot_status` fields and sleep timers.
3. **Every shell and plugin view assembled responsive toolbars imperatively twice** (`scry-iced` builder chains vs. `scry-egui` closures with manual `record_toolbar_item_width`), so moving one button required editing 22 files and invited cross-toolkit ordering and width-tracking drift.
4. **Cached-view cold-start media hydration and stale-cache `MediaStore` key pruning** were re-implemented per plugin (`X`, `Reddit`, `RSS`, `Chan`), causing identical missing-thumbnail bugs to recur across plugins.
5. **`X`, `Reddit`, `RSS`, and `UnifiedFeed` maintained parallel `iced_view` and `egui_view` card/stream rendering** duplicating badge tones, media grids, nested reply rails, and action footers above `UniversalCard`.

---

## Decision

Deepen all five seams sequentially as five independently verified slices:

1. **`scry-runtime::http` Checked Execution Seam:** Add `reqwest` (`default-features = false, features = ["rustls", "json"]`) directly to `scry-runtime` (keeping `scry-core` pure and `--no-default-features` zero-GUI). Provide one checked HTTP execution module with two explicit policies: `OriginScoped` (default `User-Agent`, `SandboxRedirectGuard`, `CookieStore`/`EndpointRateLimiter` integration, structured tracing) and `PublicCookieless` (zero cookies, global `User-Agent`, bounded redirect loop with per-hop DNS-pinned public-IP SSRF validation and optional host allowlist, gated by `allow_loopback_http` for sandboxed tests).
2. **`ShellCore` Typed `TabToast` Seam:** Replace `tab_screenshot_statuses: HashMap<TabId, (String, ...)>` and `ViewRouter::on_screenshot_status_changed` reverse-mirroring with a single typed `TabToast` module in `ShellCore` carrying semantic tone (`Progress`/`Info`/`Success`/`Warning`/`Error`), `IconId`, text, and deterministic timestamp-based `expires_at` (no per-plugin sleep timers). Plugins emit toast intents via `PluginOutcome`; both `BrowserShell` adapters render directly from `TabToast`.
3. **Declarative `ToolbarSpec` Seam:** Introduce toolkit-free `ToolbarSpec` in `scry-core` (mirroring `SettingsSectionSpec` in `scry-runtime`) covering title, metadata pills, `RefreshWave`, archive controls, `IconId` buttons/toggles/fixed-width controls, typed semantic `Badge` items, and filter inputs. Render through one `scry-iced` adapter and one `scry-egui` adapter (automatically calling `record_toolbar_item_width`), eliminating toolkit escape hatches.
4. **Shared Cached-View Media Hydration Seam (`scry-runtime`):** Centralize cold-start missing-media download planning, stale-while-revalidate refresh batching, evicted `MediaStore` key pruning, and `PrivateTab` RAM-only (`MediaKey::Ephemeral`) vs. normal `MediaKey::Disk` routing inside `scry-runtime`, leaving URL construction, CDN headers, and SQLite schemas inside each `PluginCore`.
5. **Deepened `UniversalCard` & `VirtualStream` Adapters:** Extend `UniversalCard` and `VirtualStream` across `scry-core`, `scry-iced`, and `scry-egui` to render declarative header badges, `CardMediaGrid` tiles, nested reply rails, and action footers for `UnifiedFeed`, `RSS`, `Reddit`, and `X` — intentionally leaving `ChanPlugin`'s bespoke post card (4chan quote backlinks, multi-attachment file/soundpost rows, country + Extra Flags, inline delete bars) and X's composer/poll modals plugin-owned.

---

## Consequences

- **Positive:** Single locality for HTTP safety/UA/logging, toast tones/expiry, toolbar ordering/width tracking, `PrivateTab`-safe cold-start hydration, and feed card rendering across both `iced` and `egui`.
- **Trade-off:** `scry-runtime` now depends on `reqwest` (`rustls`), which is already in the workspace dependency graph via all four web plugins; `scry-core` remains 100% dependency-pure (`serde` + `serde_json` only) and `--no-default-features` remains 100% zero-GUI.
- **Boundary Preserved:** `ChanPlugin`'s imageboard-specific post card remains bespoke rather than forcing 4chan-specific layout mechanics into `UniversalCard`.
