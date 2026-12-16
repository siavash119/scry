# Rust 14-Crate Workspace & Core Traits

For portable architecture, profiles, and plugin lifecycle contracts, see [`docs/spec/01-architecture-and-profiles.md`](../spec/01-architecture-and-profiles.md).

---

## 1. Crate Dependency Map

| Crate | Path | Dependencies / Role |
|---|---|---|
| `scry-core` | `crates/scry-core/` | Pure domain (`serde` + `serde_json` only; zero GUI/OS/network/SQLite). Owns `TabId`, `WindowWorkspace<W, R>`, `TabTree<R>`, `RouteHistory<R>`, `PluginTabStore<S>`, `VirtualStream<SubKey>`, `UniformGridLayout`, `InlineReplyTree`, `FlatReplyTree<Id>`, `NestedCardNode<T>`, `StreamJumpList<SubKey>`, `RefreshWave`, `IconId` (embedded Font Awesome Classic Solid SVG registry), `TabToast`, `ToolbarSpec<M>`, `StreamPageSpec<M>`, `StreamCardSpec<M>`, `StreamMediaGridSpec<M>`, `StreamQuotedCardSpec<M>`, `StandardScreenshotJob`, `UniversalCardSpec`, `CardBadgeSpec`, `CardActionSpec<M>`, `RichTextSpan<Link>`, `TextMeasurer`, `CookieStore`, `RetentionPolicy`, `ShellSettings`, `SettingsBundle`, `ShellCommand`, `default_stream_keybind_specs()`, `CompiledScopedKeybinds`, `TestSandbox`. |
| `scry-runtime` | `crates/scry-runtime/` | Toolkit-free runtime (zero `iced`, `egui`, `eframe`, `wgpu`, `vello-cpu`, `tiny-skia`, `rfd`). Owns `ShellCore`, `RuntimeRouter`, `ShellProfile`, `PluginContext`, `PluginCore`, `PluginOutcome`, `TabToastIntent`, `plugin_policies` (`classify_auth_recovery_action`, `apply_auth_recovery_resolved`, `apply_plugin_card_layout_policy`, `apply_plugin_archive_policy`), `SettingsController`, `SettingsSectionSpec<M>`, `AgentBridge`, `ipc`, `http` (`OriginHttpSession`, `build_origin_http_client`, `build_public_cookieless_client`, `SandboxRedirectGuard`, `read_response_bytes_capped`, `log_http_response`), `stream_nav` (`dispatch_catalog_action`, `dispatch_linear_stream_action`, `compute_live_catalog_columns`), `document_store` (`DocumentStore`, `HashedMediaDir`), `media_hydration` (`resolve_media_key`, `prune_evicted_media_keys`, `seed_persisted_disk_media_urls`, `plan_missing_media_urls`), `unified_feed_spec` (`project_unified_feed_stream_card`, `project_unified_feed_screenshot_job`), `SharedCookieStore`, `EndpointRateLimiter`, `MediaStore`, `rolling_cache`, `archive_settings_ui`, `ScreenshotWorkerPool`, `ExternalMediaPlayer`, `CompiledTextMatcher`, `verified_io`. |
| `scry-iced` | `crates/scry-iced/` | `iced` `0.15-dev` shell (`BrowserShell::run`, `BrowserShell::run_standalone`), `PluginView<C>`, `StandardIcedView`, `ViewPlugin<C, V>`, `ViewRouter`, `MediaCache`, `KeyedVirtualColumn`, `UniversalCard` (`universal_card_badge_row`, `universal_card_action_footer`), `Toolbar` (`view_toolbar_spec`), `icons` (`IconId` SVG handles & buttons), `vello-cpu` offscreen renderer (`render_standard_screenshot_job`, `standard_screenshot_renderer`). Zero `egui` deps. |
| `scry-egui` | `crates/scry-egui/` | `eframe`/`egui` `0.38` shell (`default = ["wgpu"]`, optional `glow`), `PluginView<C>`, `StandardEguiView`, `ViewRouter`, `EguiVirtualStreamState`, `PrivateMediaBytesLoader`, `UniversalCard` (`ui_universal_card_badge_row`, `ui_universal_card_action_footer`), `toolbar` (`ui_toolbar_spec`), `icons` (`IconId` SVG rasterization via `egui_extras/svg` & `IconButtonStyle`), `egui-wgpu` offscreen renderer (`render_standard_screenshot_job`, `standard_screenshot_renderer`). Zero `iced` deps; `egui_extras` never enables `http` or `all_loaders`. |
| `scry-plugin-notes` | `crates/scry-plugin-notes/` | Feature-gated (`default = ["iced"]`, optional `egui`): `NotesCore` + `NotesIcedView` / `NotesEguiView`. |
| `scry-plugin-chan` | `crates/scry-plugin-chan/` | Feature-gated (`default = ["iced"]`, optional `egui`/`egui-wgpu`): `ChanCore` (`ChanRepository`, `ArchiveStore`, `archive.db`) + `ChanIcedView` / `ChanEguiView`. |
| `scry-plugin-x` | `crates/scry-plugin-x/` | Feature-gated (`default = ["iced"]`, optional `egui`): `XCore` (`XEndpoints`, `GraphQlOpsRegistry`, `XStore` two-tier `x_store.db`) + `XIcedView` / `XEguiView`. |
| `scry-plugin-reddit` | `crates/scry-plugin-reddit/` | Feature-gated (`default = ["iced"]`, optional `egui`): `RedditCore` (`RedditStore`, `reddit_store.sqlite`) + `RedditIcedView` / `RedditEguiView`. |
| `scry-plugin-rss` | `crates/scry-plugin-rss/` | Feature-gated (`default = ["iced"]`, optional `egui`): `RssCore` (`feed-rs`, `RssStore`, `rss_store.sqlite`) + `RssIcedView` / `RssEguiView`. |
| `scry-plugin-hn` | `crates/scry-plugin-hn/` | Feature-gated (`default = ["iced"]`, optional `egui`): `HnCore` (Firebase `v0` + Algolia HN API, `HnStore`, `hn_store.sqlite`) + `HnIcedView` / `HnEguiView`. |
| `scry-plugin-forum` | `crates/scry-plugin-forum/` | Feature-gated (`default = ["iced"]`, optional `egui`): `ForumCore` (pluggable `ForumEngine` starting with `XenForo2Engine`, `ForumSiteRegistry`, `ForumStore`, `forum_store.sqlite`) + `ForumIcedView` / `ForumEguiView`. |
| `scry` (root) | `Cargo.toml`, `src/main.rs` | Multi-plugin launcher (`default = ["iced", "chan", "x", "reddit", "rss", "hn", "forum"]`, optional `notes`/`egui`/`egui-glow`) using `ShellProfile::multi_plugin("scry", "scry")`. |
| `scry-chan` | `crates/scry-chan/` | Standalone single-plugin launcher (`default = ["iced"]`, optional `egui`/`egui-glow`) via `scry_runtime::launch_standalone!`. |
| `scry-x` | `crates/scry-x/` | Standalone single-plugin launcher (`default = ["iced"]`, optional `egui`/`egui-glow`) via `scry_runtime::launch_standalone!`. |

---

## 2. Feature-Flag & Headless Build Matrix

- **Zero-GUI headless build:** `cargo test --no-default-features` compiles `scry`, `scry-runtime`, and all 7 `*Core` plugins with zero GUI crates, dispatching via `RuntimeRouter::run_headless` / `RuntimeRouter::run_headless_standalone`.
- **Toolkit selection:** Root and standalone launchers resolve `--toolkit iced|egui` via `scry_runtime::resolve_process_launch_toolkit`, delegating to `scry_iced::BrowserShell` or `scry_egui::BrowserShell`.
- **Automated boundary enforcement:** `twelve_package_workspace_architecture_and_zero_panic_invariants` in `tests/workspace_hygiene_and_arch_guards.rs` verifies crate boundaries, cross-toolkit isolation, and zero `.unwrap()`/`.expect()` in production paths.

---

## 3. Key Rust Seam Patterns

- **`PluginCore` vs. `PluginView<C>`:** All domain state, networking, SQLite I/O, `PluginAgentOps`, and declarative `SettingsSectionSpec<M>` live in `PluginCore` (`TabState: Default + Send + 'static`). Transient widget caches (`MeasuredLayoutCache`, `HydratedBodyPool`, `VirtualList`, `RichTextCache`) live strictly inside `PluginView<C>` keyed by `TabId` and are evicted on tab close, history prune (`on_prune_closed`), and `AllPrivateClosed`.
- **`StandardPluginView` (`StreamPageSpec<M>`):** Standard site plugins (`ForumPlugin`, `HnPlugin`, `RedditPlugin`, `RssPlugin`, and new plugins) project a single toolkit-free `StreamPageSpec<M>` and delegate both `iced_view` (`StandardIcedView`) and `egui_view` (`StandardEguiView`) rendering, virtualization, `CatalogGrid`, `CardMediaGrid`, `AuthRecoveryBanner`, recursive nested reply rails, `HintMode` target collection (`collect_visible_hints`), and offscreen PNG screenshots (`StandardScreenshotJob` + `standard_screenshot_renderer()`) — see [ADR 0021](../adr/0021-deepen-plugin-authoring-seams.md) and [ADR 0022](../adr/0022-deepen-tab-toast-standard-views-x-and-policy-seams.md).
- **`ShellCore` Reducer:** `ShellCore::{boot, dispatch, frame}` (and `sandboxed`/`settle` for deterministic tests) drives `WindowWorkspace`, `RuntimeRouter`, `SettingsController`, `MediaStore`, and `ScreenshotWorkerPool` without touching any GUI toolkit.
- **Zero-copy media buffers:** `MediaStore` shares `Arc<[u8]>` (`SharedPrivateBytes`) and `DecodedRgbaBuffer` across workers and UI toolkits without duplicating image bytes.
