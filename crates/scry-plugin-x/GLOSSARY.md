# XPlugin & scry-x

Desktop X (`x.com`) browsing, publishing, and selective local archiving `ViewPlugin` (`XPlugin`) built on the scry browser shell, packaged either inside the multi-plugin `scry` browser or as the standalone `scry-x` application (`ShellProfile`), using personal browser-session cookies with unauthenticated guest fallback.

## Language

### Posts & Streams

**XPost**:
A single published status on X authored by an account, carrying text (standard or long-form), optional media attachments, optional quoted post or poll, engagement counts, and conversation ancestry.
_Avoid_: Tweet, StatusItem, PostBox

**Repost**:
An unedited reshare of an existing `XPost` into a user's profile and followers' feeds without additional commentary, preserving attribution to both the reposter and original author.
_Avoid_: Retweet, Boost, SharedTweet

**QuotePost**:
An `XPost` that embeds and comments on another `XPost` inline.
_Avoid_: QuoteTweet, RetweetWithComment

**CommunityNote**:
A crowd-sourced reader context note attached to an `XPost` by X's Community Notes program, providing supplemental background or corrections alongside optional source links.
_Avoid_: Birdwatch, ContextBox, FactCheck

**ConversationThread**:
A focused `XPost` together with its upstream reply-ancestor chain and downstream replies, viewable either as an indented reply tree or a flat chronological stream.
_Avoid_: TweetDetail, StatusPage, ReplyList

**Timeline**:
An ordered, cursor-paginated feed of `XPost`s and `Repost`s such as Home (Following or For You), User Profile tabs, Search results, Bookmarks, Lists, or Explore categories.
_Avoid_: TweetFeed, Wall, StatusList

**TrendLocation**:
A geographic region (worldwide, country, or city) selected per tab or as a user default to view regional trending topics without altering server-side account preferences.
_Avoid_: ExploreRegion, GeoFilter

**XFilterRule**:
A local client-side rule matching keywords, regular expressions, hashtags, or author handles that hides or collapses matching `XCard`s inside an `XStream`.
_Avoid_: ServerMute, BlockRule

**XStream**:
An X specialization of scry's `VirtualStream` over `XCard`s supporting cursor pagination, multi-media grid expansion, inline `QuotePost` cards, and keyboard navigation.
_Avoid_: TweetList, TimelineWidget

**XCard**:
An X specialization of scry's `UniversalCard` presenting author handle and avatar, `Repost` attribution, reply context, 1–4 attachment media grids, embedded `QuotePost`s or read-only polls, and Like/Repost/Bookmark actions.
_Avoid_: TweetCard, StatusRow

**XTabSession**:
The per-tab X browsing session holding loaded `ConversationThread`, `Timeline`, or `TrendLocation` data, display and filter toggles, `XDraft` composition state, inline resolved posts, and revision-tracked `XStream` projections and reply indices.
_Avoid_: XTabState, XViewModel, TabContext

### Composition & Persistence

**XDraft**:
An in-progress composition state targeting a new root `XPost`, a reply to a specific `XPost`, or a `QuotePost`, holding body text, 1–4 media attachments with optional alt-text, and submission recovery state.
_Avoid_: TweetComposer, StatusForm

**RetentionPolicy**:
The user-selected local persistence rule for normal tabs (`RollingWithArchived`, `ArchiveEverything`, or `ArchivedOnly`) governing whether browsed streams write to evictable `RollingCache`, directly to permanent `ThreadArchive`, or stay in memory unless explicitly archived.
_Avoid_: CacheMode, StorageFlag

**RollingCache**:
The bounded local store of recently browsed `XPost`s, profiles, and preview thumbnails subject to age or disk-budget eviction for fast startup and offline history.
_Avoid_: TempDB, EphemeralArchive

**ThreadArchive**:
The eviction-exempt local archive of saved `ConversationThread`s, `XPost`s, and verified original media that preserves remotely deleted entries locally instead of purging them.
_Avoid_: PinnedArchive, SavedTweets, BookmarkCache
