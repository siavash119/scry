# Rebuild Plan & Milestones Blueprint

This document provides a step-by-step blueprint for building or porting `scry-chan` (`ChanPlugin` on `Scry`) from scratch in **any GUI framework** (e.g., Iced, egui, gpui, Slint, GTK4, Qt, Dioxus). Because the core domain (`model/` & `core/`) is completely decoupled from the UI, porting to another GUI library only requires re-implementing the presentation layer (`PluginView`) against the existing domain APIs.

---

## Phase 1: Pure Domain & Storage Engine (`model/` & `cli.rs`)

These modules have **zero GUI dependencies** and should be built and unit-tested first.

### Milestone 1A — Endpoint Routing & API Parsers (`model::api`)
- Implement `ChanSite` (`four_chan()`, `eight_chan_moe()`, and `custom()`) and `parse_target_url` (`ParsedTarget`: Board, Catalog, Thread, Archive).
- Implement serde models and parsers for `boards.json`, `catalog.json`, `{page}.json` (`IndexPage`), `thread/{no}.json` (`Thread` & `Post`), and `archive.json`.
- Implement HTML entity decoding, tag stripping (`<br>` to `\n`), greentext detection, and `QuoteTarget` tokenization (`>>123456`, `>>>/g/123456`, `>>>/g/`, `https://...`).
- **Verification:** Parse all reference fixtures in `crates/scry-plugin-chan/tests/fixtures/` (`boards.json`, `catalog.json`, `index_page.json`, `thread.json`, `thread_110111460.json`, `archive.json`) with zero panics.

### Milestone 1B — Offline-First Archiver & SQLite Database (`model::archive_store`, `model::api::client`, `model::db`, `cli.rs`)
- Implement `ArchiveStore` (`crates/scry-plugin-chan/src/model/archive_store.rs`) owning the canonical local directory hierarchy `{storage_dir}/{site_id}/{board}/{YYYY-MM}/{thread_no}/` with `thread.json`, `thumbnails/{tim}s.jpg`, `{tim}{ext}`, atomic `.part` writes, magic-byte validation (`is_real_media_file`), and board-index thumbnail fallback promotion.
- Implement `ChanClient` conditional HTTP fetching (`fetch_cached_json` with `If-Modified-Since` / `304 Not Modified`) over the `TransportBackend` seam (`Reqwest` / `Fixture`) and ghost-post preservation (`deleted = Some(1)`) when merging remote thread updates into local `thread.json`.
- Implement `ArchiveDatabase` (`archive.db` in WAL mode), `ArchivedThreadRecord`, `is_fully_archived` media verification, and batch `rescan_archive`.
- Implement CLI commands: `scry-chan download <target>`, `scry-chan rescan`, and `scry-chan rebuild-db` (also mounted under `scry chan ...`).

### Milestone 1C — Tab Tree, Per-Tab Session, Keybindings, Filters & Settings (`scry-core` & `scry-plugin-chan::model`)
- Implement `TabTree` n-ary hierarchy: `add_tab`, `add_child_tab`, `remove_tab`, `move_tab` (with cycle prevention), `increase_indent`, `decrease_indent`, `flatten_visible`, `collect_child_threads`, and JSON session persistence (`tab_tree_session.json`).
- Implement `TabSession` (`crates/scry-plugin-chan/src/model/session.rs`) owning per-tab view mode (`ThreadViewMode`), catalog sort (`CatalogSort`), inline quote nesting (`nested_quotes`), media expansion (`expanded_media`), Jump List (`StreamJumpList`), and domain transitions (`toggle_quote_at_path`, `toggle_media_at_path`, `toggle_all_inline_media`, `apply_view_mode`, `apply_search_filter`, `jump_to_local_post`, `focused_post_with_context`, `focused_text_for_copy`, `update_unread_count`).
- Implement `ShellCommand`, `SharedKeybind`, and `AppCommand`, `KeybindChord::parse`, `default_keybinds`, and `compile_keybinds`.
- Implement 4chan X `FilterRule` parser (`parse_filter_line`) and matcher (`matches`) across all 14 `FilterField` categories.
- Implement `AppSettings` and `CustomColors` (19 hex color tokens) with test-environment isolation.

---

## Phase 2: GUI Shell, Views & Interactive Workflows (`PluginView`)

When implementing in any GUI framework, host `ShellCore` (`WindowWorkspace`, `RuntimeRouter`, `SettingsController`) inside `BrowserShell` and pair `ChanCore` with a `PluginView` rendering read-only `TabSession` snapshots with `AppPalette`.

### Milestone 2 — Application Shell & Tree Style Tab Sidebar
- Render left collapsible sidebar (`sidebar_width` clamped `140..=700px`) with `5px` draggable resize divider (double-click resets to `250px`).
- Render sidebar URL bar (`Ctrl+l`), `💾 Archive` and `⚙ Settings` buttons, `+ New Tab` and `📁 + Container` buttons.
- Render flattened visible tab rows with `12px * depth` indentation, drag handles (`⠿`), collapse arrows (`▶`/`▼`), unread badges (`+N` and `[N]`), inline rename (`F2`), right-click context menu, middle-click close, truncated title tooltips, and 3-cycle duplicate tab blink animation.

### Milestone 3 — Unified Toolbar, Board Index & Catalog Grid
- Implement the reusable `Toolbar` component with standardized button styles (`toolbar_button_style`, `toolbar_toggle_button_style`, `toolbar_disabled_button_style`), pills, filter input (`Ctrl+f`), and refresh button.
- Implement **Board Index View**: OP card + indented preview replies, inline media expansion, and page navigation (`◀ Prev`, `Next ▶`).
- Implement **Catalog Grid View**: responsive wrapping `180x260px` teaser cards, `150x150px` proportional thumbnails, `R: / I:` stats, and 4 sort modes (`BumpOrder`, `Date`, `Replies`, `Images`).

### Milestone 4 — Thread View, Rich Comments, Nesting & Media
- Implement **Thread View** with 4 modes: `All Posts`, `Images Only` (`i`), `Selected` (`Alt+Shift+v`), and `Gallery` (`v`).
- Render `PostCard` with alternating backgrounds (`bg_card` / `bg_card_alt`), country flags (with emoji fallback), selectable read-only comment text with syntax highlighting, clipboard copy actions (`y` for post text, `p` for original media), and wrapping `Replies: >>...` backlinks computed in O(1) time.
- Implement **Infinite Recursive Inline Nesting**: left-clicking `>>123456` or pressing `c`/`C` expands quoted/reply posts inline; `J`/`K` navigates nested replies; right-clicking jumps to the post and records in `StreamJumpList` (`Ctrl+o` / `Ctrl+i`).
- Implement **Media Pipeline**: proportional image scaling, dynamic wide-image text pushdown, animated GIF frame playback, native OS video player launch (`.webm` / `.mp4`), and reactive background thumbnail pop-in.
- Enable **middle-click autoscrolling** across all view scrollables.

### Milestone 5 — Merged Container Views & Local Archive Explorer
- Implement **Container Merged View**: combines all descendant thread tabs of a container folder into a chronological post stream with clickable source thread badges, full reply nesting, dependency cache invalidation, and bi-directional unread counter sync.
- Implement **Local Archive Explorer**: instant SQLite querying, site & board dropdown filters (`B`), `Full Media` toggle (`F`), inline media expansion, thread deletion, and `Rescan` (`Alt+r`) / `Rebuild DB`.

### Milestone 6 — In-Page Search, Settings & Posting
- Implement bottom floating **In-Page Search Bar** (`/`, `n`, `N`, `Escape`) with regex matching and card highlighting.
- Implement **SettingsWindow** (`Ctrl+,`) and inline `scry://settings` tab.
- Implement tab-scoped **QuickReplyPanel** & CAPTCHA / cookie-clearance support.

---

## Verification Checklist

1. **Zero Panics:** No `.unwrap()` on fallible user input, network payloads, or UTF-8 string slices; always check `is_char_boundary`.
2. **Test Suite:** Run `cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo test --workspace --all-features` — all unit and integration tests must pass with zero warnings and zero writes to the user's real home/config directories.
