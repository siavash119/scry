# `scry-plugin-hn` Glossary

Domain terms specific to `HnPlugin` (see [GLOSSARY-MAP.md](../../GLOSSARY-MAP.md) and root [GLOSSARY.md](../../GLOSSARY.md) for browser-shell terms).

**HnPlugin**:
The `ViewPlugin` implementation pairing `HnCore` with `HnIcedView` or `HnEguiView` to browse, cache, and archive Hacker News (`news.ycombinator.com`) inside `BrowserShell`.
_Avoid_: HnModule, HackerNewsAdapter

**HnCore**:
The toolkit-independent `PluginCore` for `HnPlugin` owning `HnRoute` parsing, hybrid Firebase `v0` + Algolia HN API fetching, `EndpointRateLimiter` pacing, `HnStore` caching/archiving, `HnTabSession` state, `FeedItem` projection, and 4 declarative settings sections.
_Avoid_: HnApp, HnEngine

**HnRoute**:
A typed Hacker News destination claimed by `HnPlugin` — a ranked feed (`Top`, `New`, `Best`, `Ask`, `Show`, `Jobs`), a story discussion thread (`item?id=<N>`), a user profile (`user?id=<handle>`), or an Algolia search query.
_Avoid_: HnUrl, HnPage

**HnTabSession**:
The per-tab state owned by `HnCore` for an open `HnRoute`, holding loaded listing stories, paged Firebase ID lists, loaded `HnCommentTree`, `VirtualStream` focus/selection/expansion state, `last_refreshed_unix`, and collapse state.
_Avoid_: HnTabState, HnViewModel

**HnStory**:
A top-level Hacker News story, Ask HN, Show HN, job posting, or poll appearing in feed listings, user profiles, search results, and at the root of a comment thread — distinct from an `HnComment`.
_Avoid_: HnPost, HnSubmission

**HnComment**:
A reply node within an `HnCommentTree`, carrying numeric item ID, author, timestamp, HN HTML body, `dead`/`deleted` flags, collapse state, and nested child replies.
_Avoid_: HnReply, HnPost

**HnCommentTree**:
The hierarchical forest of `HnComment` nodes rooted at an `HnStory`, fetched in 1 request via Algolia `items/{id}` (with automatic Firebase `item/{id}.json` fallback) and projected into a `VirtualStream` in either `Flat` (chronological default) or `Threaded` (indented rail) mode.
_Avoid_: CommentList, ThreadTree

**HnUserProfile**:
A Hacker News user profile (`user/{handle}.json`) carrying handle, karma, account creation timestamp, HTML `about` bio, and submitted item IDs.
_Avoid_: HnAuthor, HnAccount

**HnStore**:
The isolated SQLite-backed persistence layer (`hn_store.sqlite`) for `HnPlugin`, managing both a bounded `RollingCache` of visited feeds/threads and an eviction-exempt `ThreadArchive` obeying global `RetentionPolicy` with per-plugin override.
_Avoid_: HnDb, HnCache, PinnedArchive
