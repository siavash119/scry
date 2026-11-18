# Coding Standards (`bough` & `rschan`)

## 1. Zero-Panic Stability
- Never `.unwrap()` or `.expect()` on untrusted input, network responses, filesystem state, SQLite rows, or layout bounds in production paths (`#[cfg(test)]` excluded; enforced across the workspace by `test_zero_unwrap_or_expect_across_workspace_production_code`).
- Always check UTF-8 character boundaries (`str::is_char_boundary`) before slicing strings by byte index.
- Use saturating or checked arithmetic (`saturating_add`, `saturating_sub`, `.max(1)`) for layout dimensions, pixel buffers, and scroll offset calculations.

## 2. Strict Domain / GUI & Plugin Boundaries
- `crates/bough-core/`, `crates/bough-plugin-chan/src/model/`, and `crates/bough-plugin-chan/src/cli.rs` must remain 100% independent of `crates/bough-iced/`, `crates/bough-plugin-chan/src/gui/`, and `iced` (`bough-core` depends only on `serde` and `serde_json`).
- Put toolkit-free shell state (`WindowWorkspace<W, R>`, `WorkspaceEffects<W, R>`, `TabTree<R>`, `PluginTabStore<S>`, `VirtualStream<SubKey>`, `VirtualStreamPlan`, `CardWidthMode`, `MediaExpansionMode`, `ImageScalingMode`, `default_stream_keybind_specs()`, `ShellTabKind<R>`, `RouteHistory<R>`, `TabBadge`, `ThemePreset`, `PluginThemeOverride`, `DockablePanelPrefs`, `PluginCliSubcommand`, `FeedItem`, `ContainerViewMode`, `ShellSettings`, `KeybindSequence`, `CompiledSequenceMap<A>`, `CompiledKeybinds<C>`) in `crates/bough-core`, reusable Iced shell & plugin-kit hosting (`BrowserShell`, `BrowserShell::run`, `ShellWorkspace`, `PluginTopology`, `SettingsController`, `ShellProfile`, `PluginContext`, `ViewPlugin`, `ViewRouter`, `VirtualStreamController`, `KeyedVirtualColumn`, `MeasuredLayoutCache`, `UniversalCard`, `CollapsibleContainer`, `selectable_text`, `DockablePanel`, `settings_form`, `media`, `scroll_ops`, `SettingsTab`, `Sidebar`, `Toolbar`, `PageLayout`, `SearchBar`, Unix socket IPC) in `crates/bough-iced`, reference starter plugin code in `crates/bough-plugin-notes`, and imageboard domain + GUI plugin code in `crates/bough-plugin-chan`.
- Never hold a `MeasuredLayoutCache` `RwLock` guard across child widget construction, `view()`, or `layout()`. Snapshot needed dimensions in a short scoped read lock and drop the guard before building or laying out widgets.
- Keep `crates/bough` (multi-plugin shell binary) and root `rschan` (standalone `ChanPlugin` binary + library re-exports) as ~15-line launchers calling `BrowserShell::run(profile, build_router)` — never duplicate a separate application loop, CLI dispatcher, or shadow `IcedApp` shell.
- Every filesystem path setting across shell and plugin settings sections MUST use `bough_iced::settings_form::settings_path_row`, pairing an editable `text_input` with a native `rfd` `Browse…` file/folder picker (and suppressing native OS dialogs when `is_sandboxed` is `true`).
- When a CLI command requires offscreen GUI rendering (e.g. `rschan screenshot` or `bough chan screenshot`), prepare pure domain inputs in `crates/bough-plugin-chan/src/cli.rs` and invoke the headless renderer through `ViewPlugin::execute_cli` (`bough_plugin_chan::execute_cli_with_context`), honoring `ctx.effective_theme`.

## 3. Endpoint & Archive Path Routing
- Never hardcode `https://i.4cdn.org`, `https://a.4cdn.org`, or raw archive directory strings in callers.
- Construct remote API and media URLs exclusively through `ChanSite` (`site.thread_url`, `site.catalog_url`, `site.board_page_url`, `site.image_url`, `site.thumbnail_url`, `site.flag_url`).
- Construct local archive paths exclusively through instance-owned `ArchiveStore` (`thread_dir`, `thread_thumbnails_dir`, `resolve_thread_screenshots_dir`, `resolve_post_media`, `get_existing_thread_media`) and route remote/ephemeral media resolution through `ChanClient` (`Option<&ArchiveStore>`, passing `None` for `PrivateTab`s) + `bough_iced::MediaCache`. Never introduce process-global `LazyLock` media/archive caches or legacy environment-variable path overrides.
- Isolate per-plugin settings and data under `PluginContext` (`<config_dir>/plugins/<id>.json` and `<data_dir>/plugins/<id>/`).

## 4. Layout, Styling, Mouseless Operation & Screenshot Fidelity
- Compute exact dimensions from layout bounds, media aspect ratios, and `AppPalette` tokens (`SettingsController::{global_palette, content_palette, sidebar_palette}` / `ThemePreset` / `PluginThemeOverride`). Keep `ViewPlugin::view` pure (never spawn background network downloads inside `view()`).
- Every top-level view uses `Toolbar::new(palette)` with standardized button helpers (`toolbar_button`, `toolbar_toggle_button`, `toolbar_refresh_button`) and `.auto_scroll(true)` on content scrollables.
- Preserve scroll offsets and tab tree expansion state across background updates and tab switches.
- Keep every workflow, view transition, `bough://settings` section, and action completable via keyboard alone. Omit keybinding reminders from button labels and UI text (`ShellCommand` and plugin `KeybindSequence`s are user-configurable).
- When rendering post or gallery cards for offscreen screenshots (`for_screenshot: true`), suppress transient keyboard focus borders (`is_selected = false`) and interactive hover/delete chrome while preserving content state (inline-expanded images, expanded nested replies, `(You)` badges).

## 5. Offline-First & Non-Blocking I/O
- Load cached thread/board JSON from disk before issuing conditional HTTP requests (`If-Modified-Since` / `304 Not Modified`).
- Merging remote updates into local `thread.json` must preserve remotely deleted ("ghost") posts with `deleted = Some(1)` (or `filedeleted = Some(1)`).
- Keep the GUI thread non-blocking: run HTTP requests, SQLite queries, and media downloads in background tasks. Download thumbnails (`{tim}s.jpg`) automatically; download original media (`{tim}{ext}`) only on user action or CLI `download`/`screenshot --expand-images`.

## 6. Test Isolation
- Never read from or write to the user's live `shell.json`, `plugins/*.json`, `tab_tree_session.json`, `cookies.json`, IPC socket, or default storage directory during tests, and never spawn real external OS browser processes.
- Use `ShellProfile::sandboxed(name, root)` and `TestSandbox` (`tests/common/mod.rs`) or `tempfile::tempdir()` for all filesystem, database, IPC, and UI simulator tests.
