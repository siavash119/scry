# Coding Standards (`rschan`)

## 1. Zero-Panic Stability
- Never `.unwrap()` or `.expect()` on untrusted input, network responses, filesystem state, SQLite rows, or layout bounds in production paths (`#[cfg(test)]` excluded).
- Always check UTF-8 character boundaries (`str::is_char_boundary`) before slicing strings by byte index.
- Use saturating or checked arithmetic (`saturating_add`, `saturating_sub`, `.max(1)`) for layout dimensions, pixel buffers, and scroll offset calculations.

## 2. Strict Domain / GUI Boundary
- `crates/bough-core/`, `src/model/`, and `src/cli.rs` must remain 100% independent of `crates/bough-iced/`, `src/gui/`, and `iced` (`bough-core` depends only on `serde` and `serde_json`).
- Put generic browser shell state (`TabTree<R>`, `ShellTabKind<R>`, `RouteHistory<R>`, `TabBadge`, `CustomColors`, `CompiledKeybinds<C>`) in `crates/bough-core`, reusable Iced shell widgets (`Sidebar`, `Toolbar`, `PageLayout`, `SearchBar`, `BrowserShell`, `ViewRouter`) in `crates/bough-iced`, and imageboard domain state (`ChanRoute`, `TabSession<C>`, `ArchiveStore`, `ChanSite`) in `src/model/` or `src/cli.rs`.
- When a CLI command requires offscreen GUI rendering (e.g. `rschan screenshot`), prepare pure domain inputs in `src/cli.rs` and invoke the renderer from `src/main.rs` or `src/gui/`.

## 3. Endpoint & Archive Path Routing
- Never hardcode `https://i.4cdn.org`, `https://a.4cdn.org`, or raw archive directory strings in callers.
- Construct remote API and media URLs exclusively through `ChanSite` (`site.thread_url`, `site.catalog_url`, `site.board_page_url`, `site.image_url`, `site.thumbnail_url`, `site.flag_url`).
- Construct local archive paths exclusively through `ArchiveStore` (`thread_dir`, `thread_thumbnails_dir`, `thread_screenshots_dir`, `resolve_post_media`, `get_existing_thread_media`).

## 4. Layout, Styling, Mouseless Operation & Screenshot Fidelity
- Compute exact dimensions from layout bounds, media aspect ratios, and `AppPalette` tokens (`app.active_palette` / `settings.resolve_palette()`).
- Every top-level view uses `Toolbar::new(palette)` with standardized button helpers (`toolbar_button`, `toolbar_toggle_button`, `toolbar_refresh_button`) and `.auto_scroll(true)` on content scrollables.
- Preserve scroll offsets and tab tree expansion state across background updates and tab switches.
- Keep every workflow, view transition, modal, and action completable via keyboard alone. Omit keybinding reminders from button labels and UI text (`AppCommand` chords are user-configurable).
- When rendering post or gallery cards for offscreen screenshots (`for_screenshot: true`), suppress transient keyboard focus borders (`is_selected = false`) and interactive hover/delete chrome while preserving content state (inline-expanded images, expanded nested replies, `(You)` badges).

## 5. Offline-First & Non-Blocking I/O
- Load cached thread/board JSON from disk before issuing conditional HTTP requests (`If-Modified-Since` / `304 Not Modified`).
- Merging remote updates into local `thread.json` must preserve remotely deleted ("ghost") posts with `deleted = Some(1)` (or `filedeleted = Some(1)`).
- Keep the GUI thread non-blocking: run HTTP requests, SQLite queries, and media downloads in background tasks. Download thumbnails (`{tim}s.jpg`) automatically; download original media (`{tim}{ext}`) only on user action or CLI `download`/`screenshot --expand-images`.

## 6. Test Isolation
- Never read from or write to the user's live `settings.json`, `tab_tree_session.json`, `cookies.json`, or default storage directory during tests.
- Use `TestSandbox` (`tests/common/mod.rs`) or `tempfile::tempdir()` for all filesystem, database, and UI simulator tests.
