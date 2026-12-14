# Changelog

All notable changes to **scry** are documented in this file.

## [0.1.0] — 2026-12-14

Initial public release of **scry**, an offline-first, keyboard-driven Tree Style Tab desktop browser and archiver written in Rust with dual native UI frontends (`iced` and `egui`) and headless CLI/MCP tooling.

### Highlights
- **Multi-Window Tree Style Tab Shell:** Collapsible hierarchical tabs, cross-window drag-and-drop and tear-off, `PrivateTab` / `PrivateWindow` strict zero-disk-write isolation, per-tab `RouteHistory`, `QuickSwitcher` (`Ctrl+Shift+k` with viewport scrolling & `PageUp`/`PageDown`), full-text `SearchOpenTabs` (`Ctrl+Shift+f`), `Bookmark`s, `VisitHistory`, desktop notifications, `Container` tabs (`PluginMerged`, `UnifiedFeed`, `FolderOverview`), per-tab `RefreshWave` coordination, and fixed-width toolbars.
- **Built-In Content Plugins:**
  - **Chan (`chan`):** `4chan` and `8chan.moe` (LynxChan) browsing, shared virtualized `CatalogGrid` catalog/gallery views, `MultiBoard` aggregation, `VimGrid` 2D catalog navigation (`h`/`j`/`k`/`l` with `Alt+Shift+g` toggle), deterministic colored `PosterId` badges with per-thread post counts, mod/admin capcodes, optional inline country & Extra Flag region names (`show_flag_names`), `{N} IPs` / `{N} IDs` thread metrics, floating active-ID highlight/step/filter-only controls (`I`, `Alt+Shift+i`, `<`, `>`), multi-attachment cards, Quick Reply / T-Captcha, `(You)` tracking, FoolFuuka 404 catchup, 4chan X filters, and SQLite (`archive.db`) archiving.
  - **X (`x`):** Personal-session `x.com` timelines, shared virtualized `CatalogGrid` catalog view with inline focusable `Load More` tile, `Flat` (default) / `Nested` conversation threads, profiles, search, bookmarks, lists, 467-WOEID regional trends, inline image & animated GIF expansion, `XComposer` with chunked media uploads, local filter rules, and two-tier SQLite (`x_store.db`) archiving.
  - **Reddit (`reddit`):** Read-only `reddit.com` / `redd.it` subreddit listings, shared virtualized `CatalogGrid` catalog view with inline focusable `Load More` tile, `Flat` (default) / `Threaded` comment trees with `more` expansion, media galleries, and SQLite (`reddit_store.sqlite`) archiving.
  - **RSS (`rss`):** Local-first RSS 2.0, Atom 1.0, and JSON Feed 1.1 reader with HTML autodiscovery, OPML 1.0/2.0 import/export, read/unread tracking, and SQLite (`rss_store.sqlite`) archiving.
  - **Notes (`notes`):** Local-first JSON workspace notes and `"quick_note"` scratchpad panel (available in source/default builds).
- **Unified Archiving, Media & Screenshots:** Two-tier `RollingCache` / `ThreadArchive` / `FullMediaArchive` retention policies, virtualized cross-plugin `ArchiveExplorer` (`scry://archive`) with OP thumbnails, site & board/container facet filters, 1-click sort buttons, body search, and Markdown/JSON export, `SavedMedia` export, byte-budgeted `MediaStore`, `MediaLightbox` (`Z`), and chrome-free offscreen PNG `StreamScreenshot`s.
- **Mouseless Navigation, `HintMode`, Theming & Filters:** 48 `ShellCommand`s (including `foot`-style `HintMode` on `Ctrl+Shift+u` / `;` with configurable `hint_label_alphabet` and `Shift`/`Ctrl`/`Alt` modifiers, full-text `SearchOpenTabs` on `Ctrl+Shift+f`, and the live searchable `F1` / `?` `KeybindCheatSheet` overlay with in-app `Export PNG` and `scry keybinds --png`), 59 `SharedKeybind`s, configurable `FocusScrollAlignment` (`Nearest Edge`, `Top When Scrolling`, `Always Top`), main Appearance defaults for card width and tight/fixed `CatalogGrid` layout with per-plugin overrides, 10 built-in `ThemePreset`s (including `Tokyo Night` and `Arc Dark`) with WCAG contrast-aware semantic pills, Vim-style `CountPrefix` (`[N]j`/`k`, `[N]g`/`G`, `[N]e`/`z`/`Z`), `StreamJumpList`, recursive `InlineReplyTree`, and `CompiledTextMatcher` regex/substring search.
- **AgentBridge & Local IPC:** Headless `--json` CLI (`fetch`, `search`, `archive`, `export`, `save-media`, `tabs`, `open`), stdio MCP JSON-RPC 2.0 server (`scry mcp`), and local-only `0600` Unix socket / Windows Named Pipe IPC.
- **Documentation & Clean-Room Spec:** Complete 14-document language-agnostic specification suite (`docs/spec/`) and adapter-scoped Rust implementation guide (`docs/impl/`).

### Known Limitations (`v0.1.0`)
- macOS (`aarch64`) and Windows (`x86_64`) release binaries are unsigned/un-notarized.
- RSS feed fetches store `ETag`/`Last-Modified` validators in SQLite but currently send unconditional `GET` requests.
- Headless offscreen screenshots on `egui` require the default `wgpu` backend (`egui-glow` builds return a capability diagnostic).
- On Linux Wayland with the `egui` (`eframe 0.38.0`) frontend, closing a detached auxiliary window (such as Quick Reply) while the main `scry` window is occluded in the background clears the window and waits to destroy the OS window until the main window is refocused (upstream [emilk/egui#9296](https://github.com/emilk/egui/issues/9296) / [#9297](https://github.com/emilk/egui/pull/9297); unaffected on X11/Windows/macOS and on the `iced` frontend).
