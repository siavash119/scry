# ChanPlugin & scry-chan

Offline-first desktop imageboard `ViewPlugin` (`ChanPlugin`) and local media archiver built on the scry browser shell, packaged either inside the multi-plugin `scry` browser or as the standalone `scry-chan` application (`ShellProfile`), featuring recursive inline reply nesting, offscreen post screenshots, and Vim keyboard navigation.

## Language

### Post Streams & Navigation

**MultiBoard**:
A single-site composite board view combining two or more boards (or a site-defined overboard) from the same `ChanSite` into one sorted Board Index or Catalog stream with per-board source badges.
_Avoid_: CrossSiteFeed, CombinedBoard, SuperBoard

**PostAttachment**:
An individual uploaded media or file entry belonging to a post (zero, one, or many per post), carrying its own preview thumbnail, original media locator, dimensions, file metadata, spoiler state, and inline expansion/zoom state.
_Avoid_: PostFile, MediaSlot, UploadItem

**Soundpost**:
A `PostAttachment` whose original uploaded filename embeds one or more `[sound=<percent-encoded-url>]` tags referencing external companion audio (distinct from audio tracks muxed natively inside `.webm` or `.mp4` files), fetched on demand only from allowlisted HTTPS hosts with size and magic-byte verification.
_Avoid_: AudioTag, SoundLink, AudioAttachment

**TabSession**:
The per-tab imageboard browsing state holding loaded board, thread, catalog, or archive data, `PostFocus`, `PostSelection`, inline nested reply expansion paths, expanded media state, unread and `(You)` tracking, per-thread auto-refresh state, and scry `StreamJumpList` history.
_Avoid_: TabViewState, TabContext, ViewModel

**PostStream**:
An imageboard specialization of scry's `VirtualStream` over `PostCard`s (Thread, Merged Container, Board Index preview, or Archive Explorer) sharing `PostFocus` navigation, selectable comments, inline quote nesting, and media expansion.
_Avoid_: PostList, FeedView

**PostCard**:
An imageboard specialization of scry's `UniversalCard` presenting post numbers, `(You)` and reply-to-`(You)` indicators, thread status badges, country flags, `PosterId` badges with per-thread post counts, mod/admin capcodes, `>>quote` backlinks, inline nested replies, and highlighted comments.
_Avoid_: ChanCard, PostBox

**PosterId**:
A board-assigned per-thread anonymous poster identifier (such as 4chan's 8-character ID on `/pol/` or 8chan.moe's 6-character hex ID) displayed with a deterministic color badge and in-thread post count, supporting thread-wide highlighting, next/previous stepping, and filter-only narrowing.
_Avoid_: UserHash, AuthorTag, IpTag

**ExtraFlag**:
A third-party sub-national regional flag chain (`Level 1 || Level 2 || ...`, such as `California || Los Angeles`) fetched on demand from the Extra Flags API for 4chan geo-flag boards (`/int/`, `/sp/`, `/pol/`, `/bant/`) and displayed after a post's native country flag, distinct from 4chan's native `country` flag and `board_flag`.
_Avoid_: RegionFlag, SubFlag, FlagtismFlag

**MergedPostItem**:
A post from a child thread tab projected into a parent Container folder's chronological stream, tagged with its originating site, board code, and thread number.
_Avoid_: ContainerPost, FlattenedPost

**PostFocus**:
The per-tab active post or thread cursor (root post plus optional `NestedReplyPath`) targeted by single-post keyboard actions and kept clamped inside the active viewport during scrolling.
_Avoid_: SelectedPost, ActiveCard, CursorIndex

**PostSelection**:
An imageboard specialization of scry's `StreamSelection` representing marked root post numbers within a Thread or Merged Container `PostStream` targeted for selective filtering or multi-post `PostScreenshot` capture.
_Avoid_: CheckedPosts, MarkedItems, HighlightSet

**NestedReplyPath**:
An ordered chain of post references starting at a root or OP post and ending at an inline-expanded local or cross-thread quoted/replying post or Board Index preview reply, uniquely identifying a nested card at any depth.
_Avoid_: QuoteChain, ReplyTreeKey

### Composition, Screenshots & Settings

**PostDraft**:
The per-tab reply or new-thread composition state owning the selected `PostDestination`, keep-open-after-submit preference, author fields, file attachment options, preview mode, and interactive CAPTCHA challenge progress.
_Avoid_: ReplyForm, ComposerState, DraftModel

**PostDestination**:
The selected posting target for a `PostDraft` — either a new thread on a specific board or a reply to a specific live thread available from the owning tab's context.
_Avoid_: ReplyTarget, TargetRoute, PostEndpoint

**PostScreenshot**:
An imageboard specialization of scry's `StreamScreenshot` rendering a focused `PostCard` (with its inline nested replies), a `PostSelection`, or an entire Thread or Merged Container `PostStream` without window chrome or focus borders.
_Avoid_: WindowCapture, ScreenGrab, Snapshot

**ChanSettingsSection**:
The imageboard configuration sections contributed by `ChanPlugin` into scry's unified Settings view, covering reading and thread-update preferences, posting defaults and authentication, local archive storage, external archives and network rate limits, and content filters.
_Avoid_: PreferencesDialog, OptionsPopup

### Archiving, Persistence & Auth

**ChanRepository**:
The unified imageboard data and ingestion authority that satisfies board, catalog, thread, cross-thread quote, and media requests across `ChanSite`, `ExternalArchive`s, and privacy-scoped storage (`ArchiveStore` for normal tabs versus ephemeral memory for `PrivateTab`s).
_Avoid_: ChanDataService, FetchManager, ThreadLoader

**ChanSite**:
A registered remote imageboard identity in `ChanPlugin`'s site registry defining its wire dialect, base origins for board and thread data, uploaded media, static assets, and post submission, and URL matching and canonicalization rules.
_Avoid_: EndpointConfig, BoardHost, SiteUrls

**ArchiveStore**:
The local storage authority owning the site-and-board-namespaced **ThreadArchive** hierarchy, separate **RollingCache** tier, verified multi-attachment media downloads, and local thread indexing.
_Avoid_: StorageManager, FileCache, DiskHelper

**ExternalArchive**:
A third-party online imageboard archive service queried for pruned or 404'd thread posts, cross-thread post lookups, and media when the primary `ChanSite` no longer serves them.
_Avoid_: RemoteArchive, ArchiveSite, ThirdPartyArchive

**ArchiveSubpost**:
A non-4chan comment posted directly onto an `ExternalArchive` thread (identified by a parent post number and non-zero sub-post index), distinct from a `GhostPost` deleted from the primary `ChanSite`.
_Avoid_: GhostReply, SubComment

**GhostPost**:
A post previously saved in a local thread archive that has since been deleted from the remote imageboard and remains preserved locally as deleted.
_Avoid_: OrphanPost, TombstonePost

**FullMediaArchive**:
An archived thread whose OP and reply attachments all exist locally as verified original media files rather than thumbnails alone.
_Avoid_: CompleteThread, OfflineThread
