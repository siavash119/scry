# Scry Clean-Room Specification Suite

This directory contains the complete, **language- and framework-agnostic** specification for **Scry** — a local-first, keyboard-driven, offline-capable Tree Style Tab desktop browser and archiver with seven built-in content plugins (`chan`, `x`, `reddit`, `rss`, `hn`, `forum`, `notes`) and an agent-accessible CLI, MCP server, and local IPC interface.

A developer implementing Scry in any programming language and any desktop UI framework should be able to build a behaviorally compatible, on-disk-compatible, and wire-compatible implementation solely from these 16 documents and the domain terminology in [`../../GLOSSARY.md`](../../GLOSSARY.md).

---

## 1. Specification Index

| # | Document | Scope |
|---|---|---|
| 00 | [`README.md`](README.md) | Master index, normative conventions, clean-room build order, and anti-drift contract |
| 01 | [`01-architecture-and-profiles.md`](01-architecture-and-profiles.md) | Layered system boundaries, standalone vs. multi-plugin profiles, URL routing, plugin lifecycle, CLI entrypoints |
| 02 | [`02-windows-tabs-and-privacy.md`](02-windows-tabs-and-privacy.md) | Multi-window workspace, `TabTree`, drag/drop, dead-tab promotion, `RouteHistory`, `TabJumpList`, `PrivateTab` contagion & purge, `Bookmark`s, `VisitHistory`, `QuickSwitcher`, desktop notifications |
| 03 | [`03-virtual-stream-and-ui.md`](03-virtual-stream-and-ui.md) | `VirtualStream`, `UniversalCard`, `CardMediaGrid`, `RichTextSpan`, `InlineReplyTree`, `StreamJumpList`, `RefreshWave`, `DockablePanel`, `MediaLightbox`, `ContainerViewMode`, theming & fixed-width toolbars |
| 04 | [`04-keybindings-count-prefix-and-filters.md`](04-keybindings-count-prefix-and-filters.md) | 4-stage scoped keybind engine, `CountPrefix` (`0`–`9`), all 55 `ShellCommand`s + 61 `SharedKeybind`s + plugin-specific keybinds, `CompiledTextMatcher`, 4chan X & X/Feed filter rule engines |
| 05 | [`05-storage-archiving-and-media.md`](05-storage-archiving-and-media.md) | On-disk profile layout, `0600`/`0700` atomic I/O, `RetentionPolicy` (`RollingCache` / `ThreadArchive` / `FullMediaArchive`), `SavedMedia`, `ArchiveExplorer`, `MediaStore` byte-budgeted residency, `StreamScreenshot` & `ScreenshotFilenameConfig`, `ExternalMediaPlayer` / `yt-dlp` |
| 06 | [`06-networking-cookies-and-rate-limiting.md`](06-networking-cookies-and-rate-limiting.md) | `SharedCookieStore` (RFC 6265, 5 browser import formats, private overlay), `AuthRecoveryState`, `EndpointRateLimiter` |
| 07 | [`07-settings-and-persistence.md`](07-settings-and-persistence.md) | Exact `shell.json`, `tab_tree_session.json`, `cookies.json`, `SettingsBundle`, declarative Settings & search, `ShortProtocol`s |
| 08 | [`08-agent-bridge-cli-mcp-and-ipc.md`](08-agent-bridge-cli-mcp-and-ipc.md) | `--json` CLI commands, MCP stdio JSON-RPC 2.0 tool schemas, Unix domain socket & Windows Named Pipe IPC wire protocol |
| 09 | [`09-plugin-chan.md`](09-plugin-chan.md) | `chan` plugin: 4chan + 8chan.moe/LynxChan + read-only Umi Galaxy (`/lite` SSR) protocols, hyphenated `BoardCode`, `archive.db` SQLite DDL, posting/CAPTCHA/`QuickReply`, `(You)` tracking, External Archive 404 catchup |
| 10 | [`10-plugin-x.md`](10-plugin-x.md) | `x` plugin: X GraphQL/SSR/Syndication protocols, `x_store.db` SQLite DDL (two-tier), timelines/trends/conversations/profiles, `XComposer` & circuit breakers |
| 11 | [`11-plugin-reddit.md`](11-plugin-reddit.md) | `reddit` plugin: Reddit HTML + JSON read-only protocol, `reddit_store.sqlite` SQLite DDL, comment trees & `more` expansion, media galleries |
| 12 | [`12-plugin-rss.md`](12-plugin-rss.md) | `rss` plugin: RSS 2.0 / Atom 1.0 / JSON Feed 1.1 & OPML 1.0/2.0, `rss_store.sqlite` SQLite DDL, HTML autodiscovery, read/unread & article reader |
| 13 | [`13-plugin-notes.md`](13-plugin-notes.md) | `notes` plugin: local-first JSON note documents, `"quick_note"` scratchpad panel, `UnifiedFeed` projection, privacy isolation |
| 14 | [`14-plugin-hn.md`](14-plugin-hn.md) | `hn` plugin: Hacker News hybrid Firebase/Algolia protocol, `hn_store.sqlite` SQLite DDL, `Flat`/`Threaded` comment trees & `CatalogGrid` |
| 15 | [`15-plugin-forum.md`](15-plugin-forum.md) | `forum` plugin: multi-engine desktop forum reader (`XenForo2Engine`), `ForumSite` registry, `forum_store.sqlite` SQLite DDL, quote-backlink recursive nesting & `CatalogGrid` |

---

## 2. Normative Conventions

- **Requirement keywords:** **MUST**, **MUST NOT**, **SHOULD**, **SHOULD NOT**, and **MAY** carry RFC 2119 meaning.
- **Portable types:** Schemas use portable JSON/SQL types (`string`, `integer`, `uint64`, `float`, `boolean`, `array<T>`, `map<K, V>`, `T | null`). Unix timestamps are UTC seconds since 1970-01-01T00:00:00Z unless explicitly marked milliseconds.
- **Zero framework assumptions:** No document in `docs/spec/` assumes a specific programming language, async runtime, or GUI toolkit. Any layout rule is stated in device-independent logical pixels (`px`) and behavioral invariants.
- **Domain vocabulary:** Canonical domain terms (`TabTree`, `Container`, `PrivateTab`, `VirtualStream`, `UniversalCard`, `RefreshWave`, `RetentionPolicy`, `RollingCache`, `ThreadArchive`, `FullMediaArchive`, `SavedMedia`, `CountPrefix`, `SharedKeybind`, `ShortProtocol`, etc.) follow [`../../GLOSSARY.md`](../../GLOSSARY.md).

---

## 3. Recommended Clean-Room Build Order

Implementers building Scry from scratch should proceed in dependency order:

1. **Core Domain Layer (`01`, `02`, `04`):** Implement `TabTree`, `WindowWorkspace`, `RouteHistory`, `PrivateTab` contagion rules, `VirtualStream`, `InlineReplyTree`, `StreamJumpList`, `RefreshWave`, `CountPrefix`, keybind parser/matcher, and `CompiledTextMatcher`.
2. **Persistence & Profile Layer (`05`, `07`):** Implement `ShellProfile` directory resolution, `0600`/`0700` atomic file writes, `shell.json`, `tab_tree_session.json`, `bookmarks.json`, `visit_history.json`, `SettingsBundle`, and rolling cache eviction planning.
3. **Networking & Security Layer (`06`):** Implement `SharedCookieStore` (RFC 6265 matching, private RAM overlay, browser DB importers), `AuthRecoveryState`, and `EndpointRateLimiter`.
4. **Runtime, IPC & Agent Bridge (`01`, `08`):** Implement `RuntimeRouter`, system routes (`scry://settings`, `scry://archive`, `scry://unclaimed`), single-instance IPC (Unix socket / Named Pipe), CLI subcommands, and the MCP stdio JSON-RPC 2.0 server.
5. **UI Shell & Shared Stream Widgets (`03`, `05`):** Implement the sidebar `TabTree`, fixed-width toolbars, `UniversalCard` + `CardMediaGrid`, `RichTextSpan` renderer, `MediaStore` byte-budgeted LRU cache, `MediaLightbox`, `DockablePanel`, `QuickSwitcher`, `ArchiveExplorer`, and offscreen `StreamScreenshot` renderer.
6. **Plugins (`09` → `15`):** Implement `notes` first (minimal reference plugin), followed by `rss`, `hn`, `forum`, `reddit`, `chan`, and `x`.

---

## 4. Anti-Drift Contract

This specification suite is a **living normative contract**:
- Any change to observable behavior, SQLite DDL, JSON config/session/cookie schemas, HTTP/GraphQL/RSS/MCP/IPC wire formats, keybindings, or UI layout invariants **MUST** update the corresponding document(s) in `docs/spec/` in the same commit.
- Automated repository tests verify that `docs/spec/README.md` indexes every `docs/spec/*.md` file and that every canonical `ShellCommand`, `SharedKeybind`, and built-in plugin ID is documented in this directory.
