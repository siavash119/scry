# ADR 0021: Deepen Five Plugin-Authoring Seams for Standard Site Plugins

- **Status:** Accepted
- **Date:** 2026-12-15

## Context

As `scry` expanded beyond its original `ChanPlugin` and `XPlugin` to add `RedditPlugin`, `RssPlugin`, `HnPlugin`, and `ForumPlugin`, a clear structural pattern emerged across the four standard site plugins:

1. **HTTP transport invariants** (`SandboxRedirectGuard`, `EndpointRateLimiter`, imported `User-Agent` matching, `PrivateTab`-aware cookie headers, HTTP/1.1 title-case headers, `Set-Cookie` ingestion, `429`/`503` backoff, `401`/`403` Cloudflare/CDN challenge classification, and capped response body reads) were re-implemented in every plugin's `client.rs`. Missing any single invariant caused real bugs (e.g., lowercase HTTP/1.1 headers or mismatched `User-Agent` triggering Cloudflare 403s).
2. **Inline `Flat` reply expansion and recursive nested card trees** (`flat_expanded_replies`, order-independent cache hashing, descendant pruning on collapse, cycle-safe bounded BFS subtree expansion, pre-order forest folding, and bottom-up `NestedCardWidthTree` resolution) were duplicated across `Forum`, `HN`, and `Reddit`.
3. **`CatalogGrid` and linear stream keyboard navigation** (`Linear` vs `VimGrid` `h/j/k/l`, `Alt+Shift+g` toggle, live viewport column computation, mutually exclusive `Load More` focus, `[count]` prefixes, `ScrollIntent` emission, and screenshot intents) were duplicated across `Forum`, `HN`, `Reddit`, and `RSS`, leading to subtle drift (e.g. `Forum` and `HN` initially missing `VimGrid` and live column count).
4. **Two-tier SQLite persistence** (`RollingCache` + eviction-exempt `ThreadArchive`, `ArchivedOnly` no-file guard, `db_path.is_file()` read guard, throttled age/size pruning, `clear_rolling_cache`, `stats`, and local search) and SHA-256 verified media storage were duplicated across `ForumStore`, `HnStore`, `RedditStore`, and `RssStore`.
5. **Dual-frontend `PluginView` implementations** (`iced_view/mod.rs` and `egui_view/mod.rs`) repeated the same ~1,200-line skeleton per toolkit per plugin (toolbar, `AuthRecoveryBanner`, `CatalogGrid`, virtualized `UniversalCard` stream, recursive nested rails, `Tight` width font measurement, `TabViewCache` privacy eviction, and offscreen `StreamScreenshot` rendering).

## Decision

Introduce five deep, composable plugin-authoring seams across `scry-core`, `scry-runtime`, `scry-iced`, and `scry-egui` while keeping `ChanPlugin` and `XPlugin` on their bespoke `PluginView`s and stores and preserving ADR-0017's per-plugin SQLite isolation:

1. **`OriginHttpSession`** (`crates/scry-runtime/src/http.rs`): Single origin-scoped HTTP transport enforcing all 8 per-request invariants; migrated `ForumClient`, `HnClient`, `RedditClient`, and `RssClient`.
2. **`FlatReplyTree<Id>` & `NestedCardNode<T>`** (`crates/scry-core/src/flat_reply_tree.rs`): Generic path-keyed inline reply expansion, deterministic state hashing, pre-order forest folding (`build_nested_card_tree`), and bottom-up width resolution (`resolve_nested_card_tree_widths`); migrated `Forum`, `HN`, and `Reddit`.
3. **`StreamNavigationController`** (`crates/scry-runtime/src/stream_nav.rs`): Centralized `dispatch_catalog_action`, `compute_live_catalog_columns`, and `dispatch_linear_stream_action`; migrated `Forum`, `HN`, `Reddit`, and `RSS`.
4. **`DocumentStore` & `HashedMediaDir`** (`crates/scry-runtime/src/document_store.rs`): Reusable two-tier SQLite persistence instantiated inside each plugin's own `<plugin>_store.sqlite` (strictly preserving ADR-0017 per-plugin isolation) plus shared SHA-256 verified `0600` media helpers; migrated `ForumStore` and `HnStore` onto `DocumentStore`, and `RedditStore`/`RssStore` media hashing onto `HashedMediaDir` (preserving 100% schema compatibility with existing user `reddit_store.sqlite` and `rss_store.sqlite` files).
5. **`StreamPageSpec<M>` & `StandardPluginView`** (`crates/scry-core/src/stream_page.rs`, `crates/scry-iced/src/standard_view.rs`, `crates/scry-egui/src/standard_view.rs`): Single toolkit-free declarative page projection rendered by one `StandardIcedView` adapter in `scry-iced` and one `StandardEguiView` adapter in `scry-egui`; migrated `ForumPlugin` and `HnPlugin` (reducing each plugin's dual-frontend views from ~2,500 LOC to ~250 LOC of thin adapter glue).

## Consequences

- **Positive:** Building a new standard site plugin now requires only domain models, an `OriginHttpSession`-backed client, a thin `DocumentStore` wrapper, a `StreamNavigationController`-backed keybind handler, and one toolkit-free `project_*_page_spec` function—automatically inheriting both `iced` and `egui` frontends, `CatalogGrid`, `VimGrid` navigation, `AuthRecoveryBanner`, recursive nested cards, `Tight`/`Fixed`/`Expand` width measurement, privacy cache eviction, and offscreen PNG screenshots.
- **Positive:** Eliminated ~5,000+ lines of duplicated transport, persistence, navigation, and GUI code across existing standard plugins, preventing future cross-plugin drift.
- **Neutral / Trade-offs:** `ChanPlugin` and `XPlugin` remain on their specialized views and stores due to their richer custom workflows (reply posting, multi-board catalogs, inline captchas, X GraphQL/media timelines). `RedditPlugin` and `RssPlugin` keep their bespoke `CardMediaGrid` / OPML views while sharing `OriginHttpSession`, `FlatReplyTree`, `StreamNavigationController`, and `HashedMediaDir`.
