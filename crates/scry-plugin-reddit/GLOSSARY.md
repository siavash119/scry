# `scry-plugin-reddit` Glossary

Domain terms specific to `RedditPlugin` (see [GLOSSARY-MAP.md](../../GLOSSARY-MAP.md) and root [GLOSSARY.md](../../GLOSSARY.md) for browser-shell terms).

**RedditPlugin**:
The `ViewPlugin` implementation pairing `RedditCore` with `RedditIcedView` or `RedditEguiView` to browse, cache, and archive Reddit (`reddit.com`, `redd.it`) inside `BrowserShell`.
_Avoid_: RedditModule, RedditAdapter

**RedditCore**:
The toolkit-independent `PluginCore` for `RedditPlugin` owning `RedditRoute` parsing, public `.json` + `SharedCookieStore` fetching, `EndpointRateLimiter` pacing, `RedditStore` caching/archiving, `RedditTabSession` state, `FeedItem` projection, and declarative settings sections.
_Avoid_: RedditApp, RedditEngine

**RedditRoute**:
A typed Reddit destination claimed by `RedditPlugin` — a subreddit or multireddit listing (with sort/time-range), a submission comment thread (or direct comment permalink), a user profile, or a global/subreddit search query.
_Avoid_: RedditUrl, RedditPage

**RedditTabSession**:
The per-tab state owned by `RedditCore` for an open `RedditRoute`, holding loaded listing or thread data, `VirtualStream` focus/selection/expansion state, `last_refreshed_unix`, pagination cursor (`after`), and cached card projections.
_Avoid_: RedditTabState, RedditViewModel

**RedditSubmission**:
A top-level Reddit thread starter (self-text, link, image, gallery, video, or crosspost) appearing in subreddit listings, user profiles, search results, and at the root of a comment thread — distinct from a `RedditComment`.
_Avoid_: RedditPost, RedditOp

**RedditComment**:
A reply node within a submission's discussion hierarchy, carrying author, flair, score, timestamp, body text, collapse state, and nested child replies or unloaded `more` continuation stubs.
_Avoid_: RedditReply, RedditPost

**RedditCommentTree**:
The hierarchical forest of `RedditComment` nodes and `more` continuation stubs rooted at a `RedditSubmission`, projected into a `VirtualStream` with collapsible subtrees and depth rails.
_Avoid_: CommentList, ThreadTree

**RedditStore**:
The isolated SQLite-backed persistence layer for `RedditPlugin`, managing both a bounded `RollingCache` of visited listings and threads and an eviction-exempt `ThreadArchive` (supporting both per-thread archiving and an "Archive all visited threads" retention policy).
_Avoid_: RedditDb, RedditCache, PinnedArchive
