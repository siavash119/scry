# RssPlugin Glossary

## Core Concepts

- **RssPlugin**: The local-first RSS 2.0, Atom, and JSON Feed 1.1 reader and offline archiver plugin (`rss`) packaged inside `scry`, exposing subscribed feeds and individual feed streams into `UnifiedFeed`, `ArchiveExplorer`, `QuickSwitcher`, and `AgentBridge`.
- **RssRoute**: A canonical route claimed by `RssPlugin` — either a single feed stream (`Feed`), an individual article view (`Article`), or the aggregated subscription overview (`Subscriptions`).
- **FeedSubscription**: A user-tracked syndication feed URL persisted in `RssStore` with its display title, site link, optional folder category, and refresh metadata, importable and exportable via OPML.
- **FeedEntry**: A single normalized syndication item (article, blog post, or enclosure) parsed from RSS 2.0, Atom, or JSON Feed 1.1 with stable identity, publication timestamp, sanitized body text, optional lead media URL, and local read/unread state.
- **FeedAutodiscovery**: The fallback lookup that inspects an HTML page opened via `rss:<url>` for `<link rel="alternate">` syndication tags and resolves the canonical feed URL automatically.
- **OpmlDocument**: A standard OPML 1.0/2.0 outline file used to bulk-import or export `FeedSubscription` lists across feed readers.
- **RssStore**: The per-plugin SQLite WAL store holding `FeedSubscription`s, cached `FeedEntry` streams (`RollingCache`), and user-preserved offline feeds (`ThreadArchive` / `FullMediaArchive`) with owner-only `0600` file permissions and strict zero-disk-write `PrivateTab` isolation.
