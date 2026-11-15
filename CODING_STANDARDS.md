# Coding Standards (`bough` & `rschan`)

## 1. Zero-Panic Stability
- Never `.unwrap()` or `.expect()` on untrusted input, network responses, filesystem state, SQLite rows, or layout bounds in production paths (`#[cfg(test)]` excluded; enforced across the workspace by `test_zero_unwrap_or_expect_across_workspace_production_code`).
- Always check UTF-8 character boundaries (`str::is_char_boundary`) before slicing strings by byte index.
- Use saturating or checked arithmetic (`saturating_add`, `saturating_sub`, `.max(1)`) for layout dimensions, pixel buffers, and scroll offset calculations.

## 2. Strict Domain / GUI & Plugin Boundaries
- `crates/bough-core/`, `crates/bough-plugin-chan/src/model/`, and `crates/bough-plugin-chan/src/cli.rs` must remain 100% independent of `crates/bough-iced/`, `crates/bough-plugin-chan/src/gui/`, and `iced` (`bough-core` depends only on `serde` and `serde_json`).
- Put toolkit-free shell state (`TabTree<R>`, `ShellTabKind<R>`, `RouteHistory<R>`, `TabBadge`, `ThemePreset`, `PluginThemeOverride`, `FeedItem`, `ContainerViewMode`, `ShellSettings`, `KeybindSequence`, `CompiledSequenceMap<C>`) in `crates/bough-core`, reusable Iced shell hosting (`BrowserShell`, `ShellProfile`, `PluginContext`, `ViewPlugin`, `ViewRouter`, `SettingsTab`, `AuxiliaryWindow`, `Sidebar`, `Toolbar`, `PageLayout`, `SearchBar`, Unix socket IPC) in `crates/bough-iced`, reference starter plugin code in `crates/bough-plugin-notes`, and imageboard domain + GUI plugin code in `crates/bough-plugin-chan`.
- Keep `crates/bough` (multi-plugin shell binary) and root `rschan` (standalone `ChanPlugin` binary + library re-exports) as thin launchers over `BrowserShell` + `ShellProfile` + `ViewRouter` — never duplicate a separate application loop.
- When a CLI command requires offscreen GUI rendering (e.g. `rschan screenshot` or `bough chan screenshot`), prepare pure domain inputs in `crates/bough-plugin-chan/src/cli.rs` and invoke the headless renderer through `bough_plugin_chan::execute_plugin_cli`.

## 3. Endpoint & Archive Path Routing
- Never hardcode `https://i.4cdn.org`, `https://a.4cdn.org`, or raw archive directory strings in callers.
- Construct remote API and media URLs exclusively through `ChanSite` (`site.thread_url`, `site.catalog_url`, `site.board_page_url`, `site.image_url`, `site.thumbnail_url`, `site.flag_url`).
- Construct local archive paths exclusively through `ArchiveStore` (`thread_dir`, `thread_thumbnails_dir`, `thread_screenshots_dir`, `resolve_post_media`, `get_existing_thread_media`).
- Isolate per-plugin settings and data under `PluginContext` (`<config_dir>/plugins/<id>.json` and `<data_dir>/plugins/<id>/`).

## 4. Layout, Styling, Mouseless Operation & Screenshot Fidelity
- Compute exact dimensions from layout bounds, media aspect ratios, and `AppPalette` tokens (`app.active_palette` / `ThemePreset` / `PluginThemeOverride`).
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
