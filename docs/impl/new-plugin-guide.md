# New Plugin Implementation Guide

This guide is the authoritative checklist for building a new first-class plugin crate (`crates/scry-plugin-<id>`) in `scry` so it ships with full dual-toolkit (`iced` + `egui`), keyboard, privacy, archiving, and `AgentBridge` parity on the first pass.

For portable contracts, schemas, and keybind registries, see [`docs/spec/README.md`](../spec/README.md). For crate boundaries and zero-panic rules, see [`rust-workspace.md`](rust-workspace.md) and [`CODING_STANDARDS.md`](../../CODING_STANDARDS.md).

---

## 1. Crate Structure & Six Deep Plugin-Authoring Seams

Before writing boilerplate, use the shared seams introduced in [ADR 0021](../adr/0021-deepen-plugin-authoring-seams.md) and [ADR 0022](../adr/0022-deepen-tab-toast-standard-views-x-and-policy-seams.md) (modeled on `crates/scry-plugin-forum`, `crates/scry-plugin-hn`, `crates/scry-plugin-reddit`, and `crates/scry-plugin-rss`):

1. **HTTP Transport (`scry_plugin_sdk::OriginHttpSession`)**: Wrap all origin requests in `OriginHttpSession` (`OriginHttpRequest::new(...).accept(...)`) instead of calling `reqwest` directly. You automatically get sandbox loopback enforcement, live `ProxyPolicy` reloading (`set_proxy_policy`), `EndpointRateLimiter`, imported `User-Agent` matching, `PrivateTab`-aware cookies, HTTP/1.1 title-case headers, `Set-Cookie` ingestion, `429`/`503` backoff, `401`/`403` challenge classification, and capped body reads.
2. **Inline Flat Reply Expansion & Recursive Trees (`scry_core::{FlatReplyTree, NestedCardNode, build_nested_card_tree, resolve_nested_card_tree_widths}`)**: Store `FlatReplyTree<Id>` on your tab session instead of a raw `HashSet<Vec<Id>>` to get descendant pruning, cycle-safe bounded `L` subtree expansion, and order-independent cache hashing for free.
3. **Catalog & Stream Keyboard Navigation (`scry_plugin_sdk::{dispatch_catalog_action, dispatch_linear_stream_action, compute_live_catalog_columns}`)**: Delegate `CatalogGrid` (`Linear` vs `VimGrid`, `Alt+Shift+g`, live viewport `cols`, exclusive `Load More` focus) and linear stream/selection/screenshot `SharedStreamAction`s to `StreamNavigationController`.
4. **Two-Tier SQLite Persistence (`scry_plugin_sdk::{DocumentStore, HashedMediaDir}`)**: Wrap `DocumentStore::new(data_dir.join("<id>_store.sqlite"))` for isolated per-plugin WAL persistence with `ArchivedOnly` no-file guards, throttled rolling eviction, `clear_rolling_cache`, `stats`, and local search. Use `HashedMediaDir` for SHA-256 magic-byte-verified `0600` media files.
5. **Dual-Frontend Rendering, `HintMode`, & Screenshots (`scry_core::{StreamPageSpec, StandardScreenshotJob}` + `scry_iced::StandardIcedView` / `scry_egui::StandardEguiView`)**: Project your tab session once in `core/page_spec.rs` into a toolkit-free `StreamPageSpec<Message>` (`ToolbarSpec`, `AuthRecoveryState`, `Catalog` or nested `Stream` with optional `StreamMediaGridSpec` / `StreamQuotedCardSpec`). Derive `HintMode` targets via `page.collect_visible_hints(...)` so IDs stay in lockstep with rendered `HintLabel`s, and use `StandardScreenshotJob` + `standard_screenshot_renderer()` for offscreen PNG capture.
6. **Policy Coordinators & Floating `TabToast` (`scry_plugin_sdk::{classify_auth_recovery_action, apply_auth_recovery_resolved, apply_plugin_archive_policy, apply_plugin_card_layout_policy}` + `PluginOutcome::push_tab_toast`)**: Delegate `AuthRecoveryBanner` (`PrivateTab`-isolated retry) and settings overrides to `plugin_policies`, and emit all transient notifications via `PluginOutcome::push_tab_toast` (rendered as a zero-shift floating bottom-center pill — never render status pills in top toolbars).

```text
crates/scry-plugin-<id>/
  Cargo.toml              # version/edition/license/repository.workspace = true; NO redundant `homepage`
  GLOSSARY.md             # Plugin-specific canonical domain terms + "Avoid:" aliases
  src/
    lib.rs                # Public re-exports + `pub type <Id>Plugin = <Id>Core;` + CLI screenshot wrapper
    model/                # Pure data types: route, story/post, comment tree, HTML/markdown -> RichTextSpan, settings
    client.rs             # Origin HTTP client backed by `scry_plugin_sdk::OriginHttpSession` (injectable base URLs)
    store.rs              # Thin typed wrapper over `scry_plugin_sdk::DocumentStore` (`<id>_store.sqlite`)
    cli.rs                # Toolkit-free CLI subcommands (`screenshot`, optional `download`/`import-cookies`)
    core/
      mod.rs              # `PluginCore` impl, `<Id>TabSession` (with `FlatReplyTree`), `<Id>Message`, `UnifiedFeed`, `HintMode`
      card_spec.rs        # Toolkit-independent card + `CatalogTileSpec` projections & `NestedCardNode` helpers
      page_spec.rs        # Single toolkit-free `StreamPageSpec<Message>` projection for both frontends
      keybinds.rs         # `StreamNavigationController` (`dispatch_catalog_action` / `dispatch_linear_stream_action`) + plugin actions
      settings_spec.rs    # Declarative `SettingsSectionSpec` builders
      agent_bridge.rs     # Stateless `PluginAgentOps` (`fetch`, `search`, `list_archives`, `archive_thread`, `delete_archive_entry`)
    iced_view/mod.rs      # `#[cfg(feature = "iced")]` ~120-LOC adapter over `scry_iced::StandardIcedView`
    egui_view/mod.rs      # `#[cfg(feature = "egui")]` ~120-LOC adapter over `scry_egui::StandardEguiView`
  tests/
    <id>_plugin.rs        # Loopback HTTP, `PrivateTab` isolation, `AgentBridge`, keybinds, dual-frontend screenshots
```

### Cargo & Shell Touchpoints
1. **`crates/scry-plugin-<id>/Cargo.toml`**:
   - `[features]`: `default = ["iced"]`, `iced = ["dep:scry-iced", "dep:iced"]`, `egui = ["dep:scry-egui", "dep:egui", "dep:egui_virtual_list"]` (`egui` must never pull `wgpu` or `iced`).
   - `[dependencies]`: `scry-iced`, `iced`, `egui`, `egui_virtual_list` strictly `optional = true`; `scry-egui = { workspace = true, optional = true, default-features = false }`.
   - `[dev-dependencies]`: never pull `scry-iced`, `scry-egui`, `iced`, `egui`, `eframe`, or `wgpu` unconditionally.
2. **Root `Cargo.toml`**: add to `[workspace].members`, `[workspace.dependencies]` (`default-features = false`), `[dependencies]` (`optional = true`), `[features]` (`<id> = ["dep:scry-plugin-<id>"]`, `default` if shipped by default, `scry-plugin-<id>?/iced` under `iced`, `scry-plugin-<id>?/egui` under `egui` and `egui-glow`).
3. **`src/main.rs`**: register `#[cfg(feature = "<id>")]` inside `register_compiled_plugins!`.
4. **`crates/scry-core/src/profile.rs`**: add shorthand prefix (e.g. `hn:` → `https://news.ycombinator.com/`) to `default_short_protocols()` if applicable.
5. **Packaging**: add `<id>` to `scripts/build.sh` and `.github/workflows/release.yml`.

---

## 2. Views, Defaults & Typography

### Listings: `Stream` (Default) ↔ Shared `CatalogGrid`
- Default to `scry_core::ListingViewMode::Stream`; toggle to `ListingViewMode::Catalog` via `V` (`SharedStreamAction::ToggleCatalog`) and a toolbar toggle button.
- Project each listing item to `scry_core::CatalogTileSpec` and render with:
  - `scry_iced::catalog::{view_catalog_grid, CatalogGridViewSpec, CatalogLoadMoreTile}`
  - `scry_egui::catalog::{ui_catalog_grid, CatalogGridEvent, CatalogLoadMoreTile}`
- Use `scry_core::UniformGridLayout::from_item_heights`, `step_catalog_grid`, and `visible_catalog_grid_range` for virtualized 2D geometry and keyboard navigation:
  - **Respect `CatalogNavigationMode` (`Linear` vs `VimGrid`):** Inherit `CardLayoutSettings::catalog_navigation_mode` (via `effective_card_layout(global_card_layout)`) with a per-tab `catalog_navigation_mode_override` toggled by `SharedStreamAction::ToggleCatalogNavigationMode` (`Alt+Shift+g`) — never hardcode `grid_nav_2d` to `true` or `false`. In `Linear` mode, `j`/`k` step sequentially by 1 tile; in `VimGrid` mode, `h`/`l` step left/right and `j`/`k` step down/up by one row.
  - **Compute `cols` live from viewport width:** Derive `cols` via `scry_core::compute_uniform_grid_columns((vp_w - 2.0 * GRID_VIEWPORT_PADDING).max(CATALOG_CARD_OUTER_WIDTH), CATALOG_CARD_OUTER_WIDTH, GRID_CARD_GAP)` (using `stream.viewport_width`, falling back to `ctx.window_size.width`) rather than relying solely on a cached `catalog_cols` updated on scroll events.
- When more pages exist, append an inline keyboard-focusable **Load More** tile (`CatalogLoadMoreTile`) as the final grid tile (never highlight both the last story tile and `Load More` simultaneously).
- Respect `scry_core::GalleryLayoutMode` (`Tight` default = hug thumbnail aspect ratio; `Fixed` = uniform slots).

### Threads: `Flat` Chronological (Default) ↔ `Threaded` & Recursive Card Nesting
- Default all discussion/comment plugins to **`Flat` chronological** order (`default_thread_sort: Oldest`, `thread_view_mode: Flat`), with `v` toggling **`Threaded`** mode and a toolbar sort selector.
- **Default Nesting Convention (True Recursive `UniversalCard` Nesting):**
  - **All plugins must nest child replies *inside* their parent `UniversalCard`** in both `Threaded` mode and `Flat` mode (when inline replies are expanded) — **never** render nested replies as flat `Space`-indented sibling cards!
  - Project thread cards into a recursive `*NestedCardNode { item_key, card_idx, spec, raw_depth, children }` tree (preserving each card's flat `card_idx` 1-to-1 with `project_cards` so focus and keyboard navigation stay exact).
  - Resolve outer widths bottom-up using `scry_core::{NestedCardWidthTree, compute_nested_card_outer_width, nested_card_rail_overhead, child_nested_avail_width}` so parent cards automatically expand to contain wider nested children plus rail overhead.
  - Render nested children inside the parent card with:
    - **`iced`:** `UniversalCard::push_nested_child(child_el, Length::Fill, child_is_focused)` (wraps each child in `universal_card_nested_rail`)
    - **`egui`:** `UniversalCard::extra_children(|ui| { show_nested_card_rail(ui, child_is_focused, for_screenshot, p, |ui| { ... }) })`
  - Give nested levels (`visual_depth > 0`) `NESTED_CARD_PADDING`, card-derived recessed backgrounds via `scry_iced::nested_card_surface(p, is_alt)` / `scry_egui::nested_card_surface(p, is_alt)` (never `bg_input` / `bg_input_alt`, which are pure white on light presets like Yotsuba / Yotsuba B / Photon), and a subtle `1.0`px depth-colored border (`accent`, `accent_orange`, `accent_green`, `border_subtle`), capping visual indentation at `max_comment_indent_depth` (flattening deeper overflow siblings cleanly).
  - Apply the same recursive tree renderer in `render_screenshot` so captured threads and multi-selected parent+child cards preserve true nesting in exported PNGs.
- **Inline reply nesting in `Flat` mode** (matching `ChanPlugin`, `XPlugin`, `RedditPlugin`, and `HnPlugin`):
  - Track expanded inline reply paths (`flat_expanded_replies: HashSet<Vec<Id>>`, capped at `MAX_FLAT_INLINE_NESTED_DEPTH`) and include a deterministic `flat_expanded_replies_hash()` in both `iced` and `egui` `compute_state_hash` so toggling invalidates layout caches immediately.
  - `c` (`TogglePostNesting`): on OP story toggles all top-level inline replies; on any comment (root or inline-nested) toggles that comment's direct replies inline underneath.
  - `C` (`ToggleRootNesting`): on OP toggles all; on any comment toggles its root comment's inline branch and returns focus to that root on collapse.
  - `l` (`NestChild`) / `h` (`NestParent`) / `H` (`NestRoot`) / `J`/`K` (`NextNested`/`PrevNested`) / `CloseNested` (`Esc`/`x`) / `JumpToNestedPost` (`T`).
  - `L` (`NestExpandSubtree`): strictly local-only BFS expansion (zero network fetches), per-pass ID deduplication, capped at `scry_core::DEFAULT_MAX_FULL_SUBTREE_EXPANSION_NODES` (`150` newly added child nodes). In `Threaded` mode, uncollapse only the focused comment's subtree (never globally clear `collapsed_comments`).
  - Render clickable `▸ N replies` / `▼ N replies` footer pills so mouse users can toggle inline replies identically in both toolkits.
  - Guard all collapse/expansion mutations when `selected_only_filter` (`is_selected_only()`) is active.
- **In-thread jumps:** Provide `^ parent` / `^^ root` links that record origins in `scry_core::StreamJumpList` (`Ctrl+o` / `Ctrl+i`).

### Card Widths (`Tight` / `Fixed` / `Expand`) & Typography
- Inherit global Appearance defaults via `scry_core::PluginCardLayoutOverride` (`resolve(global_card_layout)`), synced in `PluginCore::on_shell_settings_changed`.
- **Canonical `Tight` Width Pattern (matching `ChanPlugin`):**
  - Do **not** use rough `chars * N` pixel heuristics for `Tight` mode (they over-estimate proportional fonts and leave excess whitespace on the right).
  - Instead, project each `*CardSpec` to a declarative `scry_core::UniversalCardSpec` (`header_items`, `sub_header_texts`, `heading_text`, `body_text`, `media_items`, `footer_min_width`, `padding`, `font_scale`) and measure exact rendered font metrics:
    - **`iced`:** `scry_iced::compute_universal_card_width(&u_spec, avail_w, max_w)` (uses `IcedTextMeasurer` / `cosmic-text`)
    - **`egui`:** `scry_egui::compute_egui_card_width(ui.ctx(), &u_spec, avail_w, max_w)` (uses `EguiTextMeasurer` / `egui` font galleys)
    - **Headless / unit tests:** `scry_core::compute_universal_card_width(&u_spec, avail_w, max_w, None)`
  - Combine each node's measured tight width with `scry_core::compute_nested_card_outer_width` (and `NestedCardWidthTree` for nested threads) so `Tight`, `Fixed`, and `Expand` behave identically across `iced`, `egui`, and offscreen screenshots.
- **Typography & Clickable Links:** Render story/thread titles in normal primary text color (`RichTextSpan::plain`, normal weight for long headlines via `title_normal_weight: true` in `CatalogTileSpec`) so titles are visually distinct from clickable accent-colored links (`RichTextSpan::link`, `teaser_is_link: true`). `RichTextSpan::link(...)` defaults to `RichTextStyle::Accent` with `underline: true` across both `iced` and `egui` so every clickable inline token inside comments/bodies (URLs, markdown/HTML links, `@mentions`, `#hashtags`, `r/sub`, `u/user`) is underlined and immediately distinguishable from static prose; pill/badge/chip controls (such as reply backlink pills or domain pills) do not need underlines. For inline post/reply quote links (`>>12345`, `>>>/board/12345`), use `RichTextStyle::QuoteLink` (with `underline: true`) so quotes stay visually distinct from `Accent` hyperlinks, and `RichTextStyle::AccentOrange` (with `underline: true`) for `(You)` self-quote references. Plugins using `scry_iced::build_selectable_body` (`BodyLineHighlighter`) automatically render 1px underlines for `BodyHighlight::Accent` and `BodyHighlight::QuoteLink` via `underline_line` (override `underline_line` and `clickable_ranges` when custom underlined tokens like `(You)` quotes differ from non-underlined highlights). Card click opens the discussion thread in a child tab; middle-click / Cmd-click / `Alt+o` opens in background; domain pill / `O` opens the external URL (Scry-routed first, else system browser).

---

## 3. Media, Inline Expansion, & Interleaved `LinkEmbed`s

- Expand images and animated GIFs inline (`e` / click) via `scry_core::{CardMediaGridSpec, MediaExpansionMode}` (`Thumbnail` → `Fit` → `FullResolution` `1:1` zoom via `z`), rendered by `scry_iced::CardMediaGrid` and `scry_egui::CardMediaGrid`.
- Open full-screen `MediaLightbox` (`Z`) via `PluginOutcome::open_lightbox` (`MediaLightboxRequest`) and direct `SavedMedia` export (`S` / `Alt+Shift+s`) via `PluginOutcome::saved_media_exports`.
- In `PrivateTab`s, keep all fetched media in RAM (`scry_plugin_sdk::SharedPrivateBytes`) so inline expansion never flashes empty or touches disk.
- **Interleaved `BodyBlock` & Inline `LinkEmbed` Adoption (`scry_plugin_sdk::PluginLinkEmbedHost`):** Any `StandardPluginView` plugin displaying user-authored post, comment, or article bodies should adopt shared YouTube/X `LinkEmbed` cards by wiring `PluginLinkEmbedHost` (keep `UnifiedFeed` compact without inline `LinkEmbed` cards):
  1. **Core state & messages:** Store `pub link_embeds: scry_plugin_sdk::PluginLinkEmbedHost` on `<Id>Core` and add `LinkEmbedAction { tab_id: TabId, action: scry_plugin_sdk::LinkEmbedAction }` + `LinkEmbedResolved(scry_plugin_sdk::LinkEmbedResolvedEvent)` to `<Id>Message`.
  2. **Lifecycle & privacy sync:** Call `link_embeds.sync_from_context(ctx)` in `init`, `sync_proxy_policy(policy)` in `on_proxy_policy_changed`, `sync_shell_settings(settings)` in `on_shell_settings_changed` / `on_shell_settings_changed_with_tabs` (scheduling `AutoLoad` on the active non-private tab when `AutoLoad` is enabled), `on_tab_closed(tab_id)` in `PluginCore::on_tab_closed`, `sync_profile_paths(ctx.embed_cache_dir)` on `ProfilePathsChanged`, and `on_all_private_closed()` on `AllPrivateClosed` (purging private RAM metadata and thumbnails).
  3. **Projection & layout invalidation:** In `core/page_spec.rs`, call `core.link_embeds.apply_to_nested_nodes("<prefix>", tab_id, is_private, roots, &|action| <Id>Message::LinkEmbedAction { tab_id, action })` so `StreamCardSpec::body_blocks` interleaves `BodyBlock::Text` and `BodyBlock::LinkEmbed` directly beneath each URL line (with zero overhead when `LinkEmbedMode::Off` or no embeddable URLs exist). Mix `core.link_embeds.state_hash_salt(tab_id, is_private)` into `StreamPageSpec::state_hash`.
  4. **Action dispatch & `AutoLoad`:** Route `LinkEmbedAction` to `link_embeds.handle_action(...)` and `LinkEmbedResolved` to `link_embeds.handle_resolved(ev, state.media)` (which hydrates private thumbnails into `MediaStore` via `store_ephemeral_bytes` with zero disk writes). Schedule `link_embeds.schedule_autoload_for_keys(...)` when thread/article content loads or activates (automatically clamped to `ClickToLoad` with zero fetches on `PrivateTab`s).
  5. **`HintMode` parity:** In `collect_visible_hint_targets`, map `<Id>Message::LinkEmbedAction { action, .. }` via `scry_plugin_sdk::encode_link_embed_hint_payload(action)`; in `activate_hint_target`, dispatch `scry_plugin_sdk::decode_link_embed_hint_action(target_id, kind)` back to `update` (so `HintActivationKind::Secondary` opens the embed in the system browser preserving YouTube `&t=` timestamps).
  6. **Cached-only offscreen screenshots:** In `prepare_screenshot`, call `self.link_embeds.apply_to_screenshot_cards("<prefix>", tab_id, is_private, &mut std_job.cards, state.media)` so `StandardScreenshotJob` renders only already-cached `Loaded` embed cards (including private ephemeral thumbnails via `StreamCardSpec::has_any_media()`) and suppresses `Unloaded`/`Loading`/`Failed` stubs without issuing network requests.

---

## 4. Search, Filtering, & `HintMode`

- **In-page `/` search:** Compile queries once via `scry_plugin_sdk::CompiledTextMatcher::compile_search` and report match counts via `PluginCore::search_status`.
- **`OpenTabsSearch` (`Ctrl+Shift+f`):** Implement `PluginCore::search_open_tab` (pure in-memory, zero disk/network I/O on the UI thread), `focus_item_in_tab` (emits `ScrollOp::AlignItem`), and optionally `spawn_cold_open_tab_search_task` (off-thread SQLite fallback for unhydrated non-private tabs; must return `None` for private tabs).
- **Client-side filters:** Compile user rules with `CompiledTextMatcher` supporting both `Hide` (omit card) and `CollapseStub` (1-line clickable reveal stub — never let card-click navigate when `is_filtered_stub` is true).
- **`HintMode` (`;` / `Ctrl+Shift+u`):** Implement `collect_visible_hint_targets` (using `visible_catalog_grid_range` in `Catalog` mode and `visible_stream_hint_range` in `Stream` mode) and `activate_hint_target`, and inject badges via `scry_core::inject_hint_badges_in_spans` (suppressed when `for_screenshot` is `true`).

---

## 5. Networking, Proxy Policy, Auth & Rate Limiting

- **HTTP Client Builders & Live `ProxyPolicy` Support:**
  - Prefer `scry_plugin_sdk::OriginHttpSession` for origin traffic: it stores its underlying `reqwest::Client` behind a live-updatable handle and exposes `OriginHttpSession::set_proxy_policy(&ProxyPolicy) -> Result<(), String>` (failing closed with redacted credentials when a `Manual` policy is invalid).
  - For custom origin or cookieless media/companion clients, use `scry_plugin_sdk::http::build_origin_http_client_with_proxy(timeout, Some(SandboxRedirectGuard::new(is_sandboxed, 5)), &proxy_policy)` or `build_public_cookieless_client_with_proxy(url, timeout, allow_loopback_http, context_label, &proxy_policy)` (never ad-hoc `reqwest::Client::builder()`).
  - **Live Settings Propagation:** Implement `PluginCore::on_proxy_policy_changed(&mut self, policy: &scry_core::ProxyPolicy)` on your plugin core to call `self.client.set_proxy_policy(policy)` (and update any `ExternalMediaPlayer` handle via `.with_proxy_policy(policy.clone())`). `ShellCore` invokes this hook on boot and whenever global or per-plugin proxy settings change in **Settings → Privacy & Cookies → Network Proxy**, applying updates live without restarting.
  - **Init & Headless CLI Propagation:** Apply `ctx.proxy_policy` during `PluginCore::init(&mut self, ctx: &PluginContext)` and inside every `PluginCore::execute_cli` subcommand (`download`, `screenshot`, etc.) so headless CLI commands automatically honor both saved `NetworkProxySettings` and ephemeral `--proxy <url|direct|system>` overrides.
- **Always** read response bodies via `scry_plugin_sdk::http::read_response_bytes_capped(resp, max_bytes, url)` — never unbounded `resp.text().await` or `resp.bytes().await`.
- Percent-encode all untrusted path segments and query parameters (handles, queries, IDs).
- Pace every outbound request through `scry_plugin_sdk::rate_limiter::EndpointRateLimiter` and log with `log_http_request` / `log_http_response` / `log_http_error`.
- For authenticated or CDN-gated plugins, manage session & clearance cookies with `scry_plugin_sdk::SharedCookieStore` + `scry_core::CookieDomainSpec`, expose `PluginCore::{cookie_store, cookie_domains, on_cookies_updated}`, and surface 401/403/challenge states with `AuthRecoveryState` + `AuthRecoveryBanner` + `PluginEvent::AuthRecoveryResolved`:
  - **Per-Request Imported `User-Agent` (Critical for Cloudflare `cf_clearance`):** Always override `USER_AGENT` on every outgoing request with `cookies.effective_user_agent_for_url(url, is_private)` and sync `cookies.set_default_user_agent(...)` in `init`, `on_shell_settings_changed`, and CLI entry points. Cloudflare binds `cf_clearance` to the exact browser `User-Agent` that solved the challenge; falling back to `build_origin_http_client`'s static `DEFAULT_SHELL_USER_AGENT` causes HTTP `403` even with valid imported cookies.
  - **Do Not Strip CDN Bot-Management Cookies:** Classify clearance cookies (`cf_clearance`, `__cf_bm`, `_cfuvid`, `bunny_shield`, `bunny_shield_chk`) via `.with_access_cookies(...)` and avoid overly restrictive `.with_allowed_cookies(...)` allowlists on CDN-fronted sites so `__cf_bm` / `_cfuvid` / `cf_chl_*` are preserved during browser import.
  - **Ingest `Set-Cookie` & Send Navigation Headers:** Send standard browser navigation headers (`Upgrade-Insecure-Requests: 1`, `Sec-Fetch-Dest: document`, `Sec-Fetch-Mode: navigate`, `Sec-Fetch-Site: none`) on HTML fetches, and ingest response `Set-Cookie` headers via `cookies.ingest_set_cookie_headers_for_url(final_url, &set_cookies, status.is_success(), is_private)` (calling `cookies.save_nonblocking(is_sandboxed)` only when `!is_private && mutated`).

---

## 6. Persistence, Privacy, Screenshots, & `AgentBridge`

- **Two-tier SQLite WAL (`<id>_store.sqlite`):**
  - Open via `scry_plugin_sdk::open_sqlite_rw(&path)`.
  - Resolve effective `ArchiveSettings` via `PluginArchiveOverride::resolve(global)` and obey all three `RetentionPolicy` modes:
    - `RollingWithArchived`: normal visits → `RollingCache`; explicit archives → eviction-exempt `ThreadArchive`.
    - `ArchiveEverything`: all visited threads → `ThreadArchive`.
    - `ArchivedOnly`: skip rolling-cache writes before calling `open_conn()` so no empty SQLite file is created for unarchived visits.
  - Prune rolling rows using `RollingPruneThrottle::should_run_default` + `plan_rolling_evictions`.
- **Strict `PrivateTab` isolation:**
  - Never read or write SQLite, rolling cache, or cookies on disk when `is_private` is `true`.
  - `archive_screenshot_dir` must return `None` when `snap.is_tab_private(tab_id)`.
  - Implement **all 5** `PluginView` cache-eviction hooks (`on_tab_stashed`, `on_tab_closed`, `on_tab_reset`, `on_prune_closed`, `on_all_private_closed`) delegating to `RwLockTabViewCache` (`iced`) / `TabViewCache` (`egui`), plus `on_core_outcome` (`execute_scroll_intents_with_scroll_prefs` in `iced`), `on_scroll_intent` (`egui`), and **`PluginCore::tab_scroll_restore`**.
  - **Tab-switch scroll restoration (`PluginCore::tab_scroll_restore`):** Every scrollable plugin MUST implement `tab_scroll_restore` returning `Some((scroller, sess.stream.scroll_y.max(0.0)))` — **always including `y == 0.0`** (never filter `scroll_y > 0.0`). In `iced`, `Tree::diff` matches `scrollable::State` by widget position rather than `widget::Id`, so omitting `ScrollToY(0.0)` bleeds the previous tab's scroll offset into a top-of-stream tab. Return `StreamScrollerKind::Catalog` when the tab is in `ListingViewMode::Catalog` and `StreamScrollerKind::Primary` otherwise so `StandardEguiView::on_scroll_intent` routes to the right scroller. Wrap custom `iced` scrollables in `autoscroll_scrollable_keyed(tab_id, ...)` so middle-click auto-scroll cancels on keyboard tab switches, and always execute `ScrollOp::ScrollToY` with `scroll_animation(false)` (instant snap).
- **`StreamSelection` & `StreamScreenshot`:**
  - Support `StreamSelection` marking (`ToggleSelection`, `ClearSelection`, `ToggleSelectedOnly`) with matching `Screenshot (N)` / `Clear` toolbar controls in both `iced` and `egui`.
  - Implement `PluginCore::prepare_screenshot` (returning `StandardScreenshotJob` for standard plugins) and `PluginView::render_screenshot` (delegating to `standard_screenshot_renderer()` in both `iced` and `egui`). Always pass `for_screenshot: true` and `hint_mode: None` to strip focus borders, selection chrome, collapse buttons, and hint badges. Emit user-facing notices via `PluginOutcome::push_tab_toast` (the shell renders floating bottom-center `TabToast` pills automatically — never mirror screenshot status into plugin toolbars).
- **`UnifiedFeed`, `ArchiveExplorer`, & `AgentBridge`:**
  - Implement `PluginCore::feed_items` for `UnifiedFeed`.
  - Return `Some(Arc<dyn PluginAgentOps>)` from `PluginCore::agent_ops()` (`agent_fetch`, `agent_search`, `agent_list_archives`, `agent_archive_thread`, `delete_archive_entry`, `agent_save_media`) — this powers `scry://archive`, `QuickSwitcher`, CLI `--json`, and `scry mcp`.
  - Expose CLI subcommands via `cli_subcommands`, `claims_cli_url`, and `execute_cli`.

---

## 7. Declarative Settings & Keybinds

- Expose declarative `PluginSettingsSection`s via `settings_sections()` / `settings_section_spec()` (standard sections: **Reading**, **Filters**, **Archiving & Retention**, and **Session & Auth** or **Appearance**).
- Reuse `scry_plugin_sdk::build_card_layout_controls` and `scry_plugin_sdk::build_archive_settings_card`; gate `FileDialogRequest` `browse_dialog` on `!self.is_sandboxed`.
- Opt into all 61 shared stream keybinds (`supports_shared_stream_keybinds() -> true`) and dispatch via `SharedStreamAction::from_action_id(action_id)`. Identify OP/target cards by projected card key rather than hardcoding `focused_idx == 0`.
- Declare plugin-specific bindings via `keybind_specs()` and document every new `action_id` in [`docs/spec/04-keybindings-count-prefix-and-filters.md`](../spec/04-keybindings-count-prefix-and-filters.md).

---

## 8. Documentation, Anti-Drift Guards, & Testing

1. **Docs & Glossaries:**
   - Add `crates/scry-plugin-<id>/GLOSSARY.md` and register it in [`GLOSSARY-MAP.md`](../../GLOSSARY-MAP.md).
   - Add strictly language/framework-agnostic `docs/spec/<NN>-plugin-<id>.md` (no `Rust`, `Cargo`, `iced`, `egui`, `eframe`, `wgpu`, `tokio`, `serde`, etc.) and index it in [`docs/spec/README.md`](../spec/README.md).
   - Update [`rust-workspace.md`](rust-workspace.md), [`AGENTS.md`](../../AGENTS.md), and [`README.md`](../../README.md).
2. **Workspace Guards (`tests/workspace_hygiene_and_arch_guards.rs`):**
   - Update `package_src_dirs` + package count assert, `expected_member`, `plugin_specs` (Iced/egui module isolation), built-in `plugin_id` spec check, and `plugin_specific_action_ids`.
3. **Mandatory Tests (`crates/scry-plugin-<id>/tests/<id>_plugin.rs`):**
   - Isolate all disk I/O with `scry_core::TestSandbox` / `ShellProfile::sandboxed(...)`.
   - Use local `127.0.0.1:0` loopback mock HTTP servers (never live network).
   - Cover: route parsing, untrusted HTML/markup edge cases (e.g. unclosed tags), `RetentionPolicy` (`RollingWithArchived`, `ArchivedOnly`, `ArchiveEverything`), `PrivateTab` zero-disk-write isolation, `SharedStreamAction` + `Flat` inline reply nesting (`c`/`C`/`l`/`h`/`H`/`L`/`J`/`K`/`CloseNested`/`JumpToNestedPost`), `HintMode`, `UnifiedFeed`, `AgentBridge`, and dual-frontend (`iced` & `egui`) offscreen PNG screenshots.
4. **Verification Gate:**
   ```bash
   cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
   cargo test --locked --workspace --all-features
   cargo test --locked --no-default-features
   cargo check --locked --no-default-features --features "egui,chan,x,reddit,rss,hn"
   cargo check --locked --no-default-features --features "egui-glow,chan,x,reddit,rss,hn"
   ```
