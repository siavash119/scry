# rschan

Offline-first desktop imageboard client and local SQLite archiver with a hierarchical Tree Style Tab sidebar, recursive inline reply nesting, and Vim keyboard navigation.

## Language

### Browsing & Navigation

**TabTree**:
The per-window hierarchical Tree Style Tab workspace owning root and nested child tabs, Container folders, active tab selection, unread and `(You)` badge rollups, and each tab's associated `TabSession`.
_Avoid_: TabManager, TabWorkspace, SidebarState

**AppWindowState**:
An open application window owning its own `TabTree`, sidebar visibility and URL input state, search/history overlay state, and window dimensions while sharing global `TabSession` storage, `ArchiveStore`, and closed tab/window history across windows.
_Avoid_: WindowContext, SecondaryShell

**TabSubtree**:
A detached root `TabNode` and all of its recursive descendants (with parent-child links intact) used for cross-window drag-and-drop merging, tear-off to a new window, and closed-tab history snapshots (`ClosedTabEntry`, up to 100 entries).
_Avoid_: DetachedBranch, TabFragment

**ClosedWindowEntry**:
A serialized snapshot (`WindowTreeSnapshot`) of a closed application window's `TabTree` and dimensions stored in the closed-windows history stack (up to 100 entries) for restoration via `Ctrl+Shift+n`.
_Avoid_: WindowBackup, SavedWindowState

**PrivateTab**:
An ephemeral tab (`🕶️` icon indicator) whose board, catalog, thread, media, and `(You)` reply state is held exclusively in memory without reading from or writing to `ArchiveStore`, SQLite `archive.db`, `you_posts.json`, or `tab_tree_session.json`. Child tabs opened from a `PrivateTab` automatically inherit its private status.
_Avoid_: IncognitoTab, EphemeralTab

**PrivateWindow**:
An application window in which all tabs are `PrivateTab`s and whose closed-tab and closed-window history is isolated in an ephemeral private history stack that is wiped from memory as soon as the last `PrivateWindow` is closed.
_Avoid_: IncognitoWindow, StealthWindow

**TabSession**:
The per-tab browsing state holding loaded board, thread, catalog, or archive data, `PostFocus`, `PostSelection`, inline nested reply expansion paths, expanded media and OP comment state, unread and `(You)` post counters, per-thread auto-refresh toggle state, and jump history.
_Avoid_: TabViewState, TabContext, ViewModel

**PostFocus**:
The per-tab active post or thread cursor (`TabSession::focused_idx` and optional `NestedReplyPath`) targeted by single-post keyboard actions (`j`/`k`, `c`/`C`, `e`, `q`, `y`, `p`, `Enter`) and kept clamped inside the active viewport during keyboard page/arrow scrolling and mouse/scrollbar scrolling.
_Avoid_: SelectedPost, ActiveCard, CursorIndex

**PostSelection**:
A per-tab set of user-marked root post numbers (`TabSession::selected_posts`) within a Thread or Merged Container stream targeted for batch actions such as multi-post screenshot capture.
_Avoid_: CheckedPosts, MarkedItems, HighlightSet

**PostScreenshot**:
An offscreen-rendered PNG image of a single focused post (with its inline nested replies), a `PostSelection`, or an entire Thread or Merged Container stream in its active view mode (`All`, `ImagesOnly`, or `Gallery`) without viewport chrome or focus borders.
_Avoid_: WindowCapture, ScreenGrab, Snapshot

**ScreenshotFilenameConfig**:
The user-configurable set of filename templates for `PostScreenshot` files, consisting of two base templates (`Thread` and `Container`) and three `{target}` sub-templates (`SinglePost`, `SelectedPosts`, and `FullStream`) supporting `strftime` timestamp tokens (`{%Y%m%d%H%M%S}`) and domain placeholders (`{board}`, `{thread}`, `{title}`, `{target}`, `{post}`, `{first}`, `{last}`, `{count}`, `{mode}`).
_Avoid_: ScreenshotNamingRule, ImageFilenamePattern

**PostDraft**:
The per-tab reply or new-thread composition state owning author fields, file attachment options, preview mode, and interactive CAPTCHA challenge progress.
_Avoid_: ReplyForm, ComposerState, DraftModel

**MergedPostItem**:
A post from a child thread tab projected into a parent Container folder's chronological stream, tagged with its originating board code and thread number.
_Avoid_: ContainerPost, FlattenedPost

**NestedReplyPath**:
An ordered chain of post numbers (`Vec<u64>`, starting at a root or OP post number and ending at the inline-expanded quoted/replying post number or Board Index preview reply number) that uniquely identifies an inline nested or preview reply card at any depth.
_Avoid_: QuoteChain, ReplyTreeKey

**JumpList**:
A per-tab bounded history stack of prior `(post_no, Option<NestedReplyPath>)` focus positions recorded before quote-jump navigation (`Ctrl+o` / `Ctrl+i`).
_Avoid_: ScrollHistory, BackStack

**PostStream**:
A scrollable sequence of post cards (Thread, Merged Container, Board Index preview, or Archive Explorer) sharing focus navigation, selectable comments, inline quote nesting, media expansion, and 2-slice viewport virtualization (`VirtualStreamPlan`) backed by a precomputed `StreamIndexData` cache.
_Avoid_: PostList, FeedView

**PostCardWidthMode**:
The user-configurable horizontal sizing rule for post cards across streams (`Tight` shrink-to-fit up to a maximum pixel width or `0` for unlimited viewport width, `Fixed` pixel width, or `Expand` full stream width).
_Avoid_: CardResizePolicy, HorizontalStretchMode

**SettingsModal**:
The six-category configuration window and responsive overlay (General, Auth & Posting, Storage, Theme, Keybinds, and Filters) applying preference, theme, keybind, filter, and posting-default edits immediately while staging filesystem path changes and authentication workflows.
_Avoid_: PreferencesDialog, OptionsPopup

### Archiving, Persistence & Auth

**CookieStore**:
The machine-local credential and session jar (`dirs::data_local_dir()/rschan/cookies.json`, mode `0600`) persisting imageboard authentication cookies (`pass_id`, `4chan_pass`, `cf_clearance`) and automatically updated `Set-Cookie` / `captcha_ticket` tokens outside user-versioned preferences.
_Avoid_: CookieJar, AuthConfig, SessionCookies

**ArchiveStore**:
The local storage authority owning the `{storage_dir}/{board}/{YYYY-MM}/{thread_no}/` directory hierarchy, magic-byte media verification, atomic `.part` file writes, and SQLite `archive.db` indexing.
_Avoid_: StorageManager, FileCache, DiskHelper

**GhostPost**:
A post previously saved in a local `thread.json` archive that has since been deleted from the remote imageboard and is preserved locally with `deleted = Some(1)`.
_Avoid_: OrphanPost, TombstonePost

**FullMediaArchive**:
An archived thread whose OP and reply attachments (`{tim}{ext}`) all exist on disk as verified media files rather than thumbnails alone.
_Avoid_: CompleteThread, OfflineThread
