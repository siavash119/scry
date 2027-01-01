# scry

General-purpose multi-window desktop browser shell with hierarchical Tree Style Tabs, container folders, private tabs and windows, navigation history, and pluggable custom views, shipped both as the primary multi-plugin `scry` browser and as dedicated single-plugin standalone applications (`scry-chan`, `scry-x`).

## Language

### Workspace & Windows

**BrowserShell**:
The native user-interface host for a specific toolkit that binds `ShellCore` to operating-system windows, input and focus events, clipboard and file dialogs, GPU texture caches, and `PluginView` rendering.
_Avoid_: AppWrapper, WindowManager, BrowserFrame

**ShellCore**:
The toolkit-independent heart of the browser shell owning `WindowWorkspace`, `ViewRouter` routing, unified settings, `MediaStore`, logical `DockablePanel` placement and privacy, `UnifiedFeed` state, single-instance command-line URL forwarding, and offscreen capture coordination.
_Avoid_: ShellController, RuntimeState, AppEngine

**ShellProfile**:
The explicit launch identity of an executable target configuring `BrowserShell` either as the multi-plugin `scry` browser (with `<plugin> <subcommand>` command-line dispatch and multi-plugin management) or as a dedicated standalone single-plugin application such as `scry-chan` or `scry-x` (with isolated configuration, data, and single-instance socket roots, top-level command-line subcommands, and single-plugin settings chrome).
_Avoid_: BuildFlavor, AppMode, BrandingConfig

**WindowWorkspace**:
The unified multi-window workspace owning every open window's `TabTree` and state alongside focused-window tracking, monotonic tab-identifier allocation, normal versus `PrivateWindow` closed-tab and closed-window history stacks, and multi-window session persistence.
_Avoid_: PrimarySecondarySplit, WindowRegistry

**AppWindowState**:
An open browser window owning its own `TabTree`, sidebar visibility and address bar state, history and search bar state, and window geometry while sharing global tab sessions and closed history.
_Avoid_: WindowContext, SecondaryShell

**TabTree**:
The per-window hierarchical Tree Style Tab workspace owning root and nested child tabs, Container folders, active tab selection, and recursive `TabBadge` rollups.
_Avoid_: TabManager, TabWorkspace, SidebarState

**TabSubtree**:
A detached root tab and all of its recursive descendants with parent-child links intact, used for cross-window drag-and-drop, tear-off to a new window, and closed-tab snapshots.
_Avoid_: DetachedBranch, TabFragment

**TabSelection**:
A transient, per-window set of marked tabs and an inclusive-range anchor inside a `TabTree` used for batch tree operations (drag-and-drop, indent, outdent, move up/down, close, collapse/expand, and tear-off to a new window), deduplicated to maximal selected roots in visible tree order and cleared on plain tab activation or `Escape`.
_Avoid_: MultiTabSet, HighlightedTabs, SelectedTabGroup

**TabBadge**:
A domain-neutral status indicator on a tab row representing primary unread counts, highlighted activity counts, or an alert label, rolled up across collapsed ancestor tabs and Container folders.
_Avoid_: UnreadPill, RowCounter

**WatchedTab**:
A persisted, shell-level per-tab subscription flag indicating that a non-private tab (or any descendant of a watched Container folder) should emit a single combined OS desktop notification whenever new unread items arrive while `DesktopNotificationMode` is `HighlightsAndWatched` (or `AllUnread`), suppressed while the tab is actively focused in the focused OS window.
_Avoid_: NotificationThread, FollowedTab, StarredTab

### Privacy & History

**PrivateTab**:
An ephemeral tab whose navigation state and view data exist exclusively in memory and are excluded from session persistence and normal closed-tab history; child tabs opened from a `PrivateTab` inherit its private status.
_Avoid_: IncognitoTab, EphemeralTab

**PrivateWindow**:
A browser window in which every tab is a `PrivateTab` and whose closed-tab and closed-window history lives in an isolated ephemeral stack cleared as soon as the last `PrivateWindow` closes.
_Avoid_: IncognitoWindow, StealthWindow

**CookieStore**:
An origin-scoped cookie and `User-Agent` store instantiated per `ViewPlugin` inside its isolated plugin data directory, classifying stored cookies into `AccessCookie`s and `AccountCookie`s, tracking expiry and per-domain `User-Agent` overrides (falling back to scry's global `User-Agent` when unset), and holding `PrivateTab` `Set-Cookie` rotations in an ephemeral in-memory overlay.
_Avoid_: FlatCookieMap, GlobalCookieDB

**AccessCookie**:
An anti-bot clearance or network-gateway cookie (such as Cloudflare or DDoS-Guard clearance tokens) that permits HTTP access to an origin without identifying a user account, sent in both normal tabs and `PrivateTab`s.
_Avoid_: ClearanceToken, BypassCookie

**AccountCookie**:
A login, identity, or user-session cookie (the safe default classification for non-gateway cookies) sent in normal tabs and withheld in `PrivateTab`s unless the user enables account cookies in private tabs.
_Avoid_: AuthCookie, LoginToken

**CookieDomainSpec**:
A domain claim declared by a **ViewPlugin** specifying its primary cookie origin, optional alias origins and primary-domain consolidation, which cookie names classify as **AccessCookie**s, and an optional allowlist of permitted cookie names enforced on every import into its **CookieStore**.
_Avoid_: DomainAllowlist, CookieRule, OriginFilter

**CookieImportSource**:
The user-selected browser origin for cookie imports — automatic newest-cookie discovery across installed browsers, a specific browser family, a named browser profile, or a custom profile directory — used by **AuthRecoveryBanner**, settings, and command-line cookie imports.
_Avoid_: BrowserFlag, CookieSourcePath, ProfileSpec

**AuthRecoveryBanner**:
A reusable inline recovery bar displayed when an origin withholds content behind an anti-bot challenge, account lock, or missing **AccessCookie** or **AccountCookie**, pairing an inline **CookieImportSource** selector with four recovery actions to open the target URL in an external browser, import cookies from the selected browser source, paste cookies from the clipboard into **CookieStore**, and retry the blocked request.
_Avoid_: ChallengePopup, CaptchaSolver, LoginModal

**ProxyPolicy**:
A network routing rule — `System`, `Direct`, or `Manual` (with an explicit proxy address and optional bypass list) — configured globally for the browser shell with optional per-`ViewPlugin` overrides and ephemeral command-line overrides, failing closed whenever a configured `Manual` proxy is unreachable.
_Avoid_: ProxyConfig, ProxySettings, TunnelSpec

**ClosedTabEntry**:
A snapshot of a closed `TabSubtree` and its former parent/sibling position stored in the closed-tabs history stack for restoration.
_Avoid_: DeletedTab, TabBackup

**ClosedWindowEntry**:
A snapshot of a closed browser window's `TabTree` and geometry stored in the closed-windows history stack for restoration.
_Avoid_: WindowBackup, SavedWindowState

**RouteHistory**:
The per-tab back and forward stack of prior routes visited when a tab navigates in-place rather than opening a child tab.
_Avoid_: JumpList, BrowserBackStack

**TabJumpList**:
The bounded, per-window ephemeral back and forward focus history of open tabs visited within an `AppWindowState`, pruned when tabs are closed or moved between windows and distinct from in-tab `RouteHistory`, `VisitHistory`, and in-stream `StreamJumpList`.
_Avoid_: TabHistory, MruStack

**Bookmark**:
A user-saved destination (board, subreddit, user profile, thread, or search) with an optional title and tags stored locally for quick reopening, distinct from open tabs in `TabTree` and offline `ThreadArchive` snapshots.
_Avoid_: Favorite, SavedPin, StarredTab

**VisitHistory**:
A bounded local log of recently visited non-private routes maintained for quick recall and navigation, strictly excluding `PrivateTab` and `PrivateWindow` visits.
_Avoid_: BrowsingLog, UrlCache

**QuickSwitcher**:
A keyboard-driven fuzzy search overlay for jumping across open tabs in all windows, `Bookmark`s, `VisitHistory`, `ThreadArchive`s, and shell commands without altering the direct address bar.
_Avoid_: CommandModal, OmniDropdown, FuzzyBar

**OpenTabsSearch**:
A keyboard-driven full-text search overlay (`Ctrl+Alt+f`) that searches loaded post and comment bodies across open tabs (with offline local-store fallback for unhydrated non-private tabs and strict `PrivateTab` / `PrivateWindow` isolation) and jumps directly to the matching tab and item.
_Avoid_: TabContentSearch, GlobalTabFind, OpenTabFinder

**KeybindChord**:
A single normalized keyboard combination (key plus primary, `Alt`/`Opt`, and `Shift` modifiers) whose canonical primary modifier (`Ctrl`) accepts both `Cmd` and `Ctrl` on macOS and displays using platform-native modifier labels (`Cmd`/`Opt` on macOS, `Ctrl`/`Alt` elsewhere).
_Avoid_: RawKeyString, ShortcutTuple

**KeybindCheatSheet**:
A live, read-only, searchable multi-column keyboard shortcut reference overlay (`F1` / `?`) reflecting effective user-customized bindings for the active window/plugin context (with an all-plugins toggle, Settings jump, and offscreen PNG export).
_Avoid_: ShortcutPopup, HelpDialog, KeyMapModal

**HintMode**:
An ephemeral keyboard-driven jump overlay that tags every visible `HintTarget` in the active viewport with a short, prefix-free `HintLabel` key sequence for immediate activation without a pointer.
_Avoid_: UrlMode, LinkHints, JumpOverlay

**HintTarget**:
An actionable element currently visible in the active viewport — such as a rich-text URL or link, a post quote or cross-thread reference, or a catalog tile — that can be activated directly through `HintMode`.
_Avoid_: JumpableItem, HintNode, LinkEntry

**HintLabel**:
A short, prefix-free key sequence generated from a configurable home-row-first alphabet and rendered beside a `HintTarget` while `HintMode` is active, firing immediately upon exact match.
_Avoid_: JumpTag, HintCode, KeyBadge

### Routing & Plugins

**ViewRouter**:
The routing coordinator inside `BrowserShell` that composes one or more `ViewPlugin`s in user-configured priority order, dispatching URLs across enabled plugins, preserving tabs of disabled plugins as non-destructive dormant tabs, managing isolated plugin state and settings, resolving `PluginThemeOverride`s, routing `AuxiliaryWindow`s, and rendering `Container` views across `ContainerViewMode`s.
_Avoid_: PluginManager, ViewRegistry, BrowserHost

**SettingsWindow**:
The singleton standalone preferences window hosting global shell configuration and plugin-contributed settings sections outside any browser window's `TabTree`, opened by the global settings shortcut and sidebar settings button.
_Avoid_: SettingsModal, PreferencesPopup, OptionsDialog

**SettingsTab**:
An in-window browser tab navigated to a settings address (`scry://settings`) inside a `TabTree`, rendering the same global shell and plugin settings view inline within a browser window.
_Avoid_: InlineSettingsModal, PreferencesPane

**SettingsBundle**:
A portable snapshot combining global shell preferences and every registered plugin's configuration into a single exportable and importable archive while excluding credentials, open tab sessions, and downloaded media archives.
_Avoid_: ProfileDump, ConfigBackup

**SettingsSearch**:
A live multi-token query across global shell and enabled plugin declarative settings sections inside `SettingsWindow` and `SettingsTab`, presenting directly interactive matching controls grouped by section and card with navigation back to each control's full section.
_Avoid_: SettingsFilter, GlobalSearch

**ViewPlugin**:
A self-contained site or domain module registered with `ViewRouter` that pairs a toolkit-independent `PluginCore` with a `PluginView` for the active browser shell frontend.
_Avoid_: TabApplet, SubApp, HostDelegate

**PluginCore**:
The toolkit-independent heart of a plugin that claims matching URL patterns and owns routes, per-tab state, isolated settings and declarative settings sections, scoped keybindings, background work, optional `FeedItem` projections, and headless command-line operations.
_Avoid_: HeadlessPlugin, PluginModel, DomainController

**PluginView**:
The user-interface rendering surface for a `PluginCore` that translates read-only tab and plugin state into native views, `DockablePanel` content, and optional offscreen captures for a specific browser shell frontend, owning any transient presentation caches.
_Avoid_: ViewAdapter, RendererBridge, ToolkitSkin

**PluginContext**:
The isolated runtime environment supplied by `BrowserShell` to each `ViewPlugin`, providing plugin-scoped configuration, data, and cache storage paths along with standalone versus multi-plugin launch awareness.
_Avoid_: PluginEnv, ServiceLocator

**PluginTabStore**:
The per-plugin tab-state store inside `ViewRouter` owning each tab's live plugin state, resetting state on non-matching in-place route replacement, stashing and restoring closed tab state alongside `ClosedTabEntry` and `ClosedWindowEntry`, pruning evicted history, and purging `PrivateTab` state on private-context teardown.
_Avoid_: TabStateMap, StashCache

**TabViewCache**:
The per-tab transient user-interface cache inside a **PluginView** mirroring **PluginTabStore**'s live, stashed, pruned, and **PrivateTab**-purge lifecycle so view-side layout and widget caches stay in lockstep with tab state without hand-rolled privacy tracking.
_Avoid_: ViewStateMap, PrivateTabSet, UiCacheMap

**EndpointRateLimiter**:
A shared two-lane (`Interactive` ahead of `Background`) request scheduler that paces outgoing API and media calls per origin or endpoint using minimum-interval spacing, optional per-resource poll cooldowns, in-flight request coalescing, and server-reported quota or backoff windows.
_Avoid_: ThrottleLoop, SleepTimer, PluginRateLimiter

**MediaStore**:
The shared media authority supplying plugins and views with decoded images, resampled previews, streamed animated frames, tab-scoped ephemeral downloads, and isolated `PrivateTab` media buffers wiped when private browsing closes, enforcing `MediaResidencyPolicy` across active and collapsed media.
_Avoid_: ImageCache, TexturePool, MediaLoader

**MediaResidencyPolicy**:
The user-configurable shell rule governing whether collapsed or demoted full-resolution media stays warm within a bounded memory budget (`WarmLru`) or is evicted immediately (`EvictOnCollapse`).
_Avoid_: CacheEvictionMode, TextureRetentionFlag

**MediaPinScope**:
The user-configurable shell rule defining which expanded media items count as actively pinned against eviction: only those mounted in an open window's visible viewport pass (`ViewportVisible`) or all expanded media across active tabs (`ActiveTabExpanded`).
_Avoid_: ViewportPinMode, OffscreenRetentionFlag

**EphemeralMediaRole**:
The lifecycle classification (`Thumbnail` versus `FullOriginal`) attached to tab-scoped in-memory media payloads inside `MediaStore`, allowing compact stream thumbnails to remain resident for open and stashed tabs while multi-megabyte unpinned originals demote under `MediaResidencyPolicy`.
_Avoid_: EphemeralKind, TempMediaType

**RetentionPolicy**:
The user-selected local persistence rule for normal tabs — `RollingWithArchived`, `ArchiveEverything`, or `ArchivedOnly` — configured globally in `BrowserShell` with optional per-plugin overrides, governing whether browsed threads write to evictable **RollingCache**, directly to permanent **ThreadArchive**, or stay in memory unless explicitly archived.
_Avoid_: CacheMode, StorageFlag, RollingWithPinned, PinnedOnly

**RollingCache**:
A bounded, eviction-eligible local cache of recently visited threads, listings, and preview media maintained by a `ViewPlugin` under `BrowserShell`'s **RetentionPolicy** for fast reopening and offline history, kept separate from permanent **ThreadArchive** storage.
_Avoid_: TempDB, EphemeralArchive

**ThreadArchive**:
The eviction-exempt permanent local archive of explicitly saved or auto-archived threads and their media that preserves remotely deleted posts locally instead of purging them, regardless of **RollingCache** age or size budgets.
_Avoid_: PinnedArchive, SavedThreads, BookmarkCache

**FullMediaArchive**:
A **ThreadArchive** entry whose post and reply attachments have all been downloaded and verified locally as original full-resolution media files rather than thumbnails alone.
_Avoid_: CompleteThread, OfflineThread

**ArchiveExplorer**:
The built-in cross-plugin archive browser (`scry://archive`) for listing, searching, reopening, and exporting **ThreadArchive** entries across all enabled **ViewPlugin**s in one unified view.
_Avoid_: ArchiveManager, SavedThreadsTab, ArchiveBrowser

**SavedMedia**:
Individual images, animated GIFs, or videos explicitly exported by the user (via Quick-Save to a configurable saved-media folder or via Save Media As…) independently of **RollingCache** and **ThreadArchive**.
_Avoid_: ExportedFile, MediaDump, LocalCopy

**MediaLightbox**:
A lightweight in-window full-viewport image overlay over a `VirtualStream` supporting prev/next stepping across stream media (synchronizing the originating tab's focused post), a collapsible right-edge thumbnail filmstrip for multi-item streams, `Fit ↔ 1:1` zoom, and direct `SavedMedia` export while delegating video playback to an external media player.
_Avoid_: FullscreenModal, MediaViewerPopup

**FocusScrollAlignment**:
The user-configurable scrolling policy governing how keyboard focus-step navigation aligns a newly focused stream item within the viewport: `NearestEdge` (minimal scroll to keep the item in view, aligning tall items to the entering edge), `TopWhenScrolling` (no scroll when already fully visible, aligning the item's top to the viewport top whenever scrolling is needed or the item is taller than the viewport), or `AlwaysTop` (unconditionally aligning the item's top to the viewport top on every step).
_Avoid_: ClosestRelative, ScrollSnapMode, FocusJumpMode

**AgentBridge**:
The headless structured query, local-export, and local-IPC control interface (exposed via structured command-line output and an MCP server) allowing external scripts and AI agents to search, read, archive, screenshot, save media, and organize non-private tabs while keeping `PrivateTab`s strictly invisible and remote write actions opt-in.
_Avoid_: BotApi, RemoteControlServer, AutomationHook

**DockablePanel**:
A floating, draggable, resizable secondary panel hosted by `BrowserShell` on behalf of a `ViewPlugin` — either workspace-scoped (a single panel across tabs, optionally pinned to one tab) or tab-scoped (at most one panel per tab, visible inline only on its owning tab when docked and remaining bound to its owning tab when detached) — that switches seamlessly between an in-window viewport-clamped overlay and a detached operating-system `AuxiliaryWindow`.
_Avoid_: FloatingModal, PopoutWidget

**ContextSidebar**:
A docked, resizable, collapsible right-edge pane owned by `AppWindowState` that pushes the main tab viewport rather than floating over it, hosting contextual secondary views for the active tab (such as subreddit info, a `ThreadMinimap`, or a media rail) in single-panel switcher, vertically stacked split, or slim-rail layouts, automatically hiding when the active tab offers no panels.
_Avoid_: RightDrawer, InspectorOverlay, SecondaryPanel

**ThreadMinimap**:
A slim vertical overview strip hosted inside `ContextSidebar` for any `VirtualStream` that visualizes viewport position alongside color-coded per-item markers (focus, media attachments, search matches, highlights, OP/`(You)` posts, and reply density) and supports click-to-jump and drag scrubbing.
_Avoid_: ScrollHeatmap, OverviewRuler, MiniScrollbar

**AuxiliaryWindow**:
A secondary operating-system window owned by a `ViewPlugin` and hosted by `BrowserShell` outside the main `TabTree` windows, such as a detached reply composer or pop-out media player.
_Avoid_: ChildPopup, FloatingDialog

**ContainerViewMode**:
The display mode for a `Container` folder tab: `PluginMerged` (delegated to a single plugin's custom stream when all descendants belong to it), `UnifiedFeed` (interleaving `FeedItem`s across multiple plugins chronologically), or `FolderOverview` (the structural list of child tabs).
_Avoid_: FolderLayout, GroupStyle

**NativePlugin**:
A `ViewPlugin` compiled directly into a scry or standalone binary with full access to native custom user interface views, background tasks, and headless command-line operations.
_Avoid_: BuiltinView, StaticModule

**RuntimeExtension**:
A dynamically installed, sandboxed plugin hosted through a declarative scry view adapter inside `ViewRouter` without recompiling the browser binary.
_Avoid_: DynamicLibraryPlugin, UserScript

**FeedItem**:
A domain-neutral chronological stream entry (source badge, author, timestamp, title/body summary, media preview, unread state, and target `NavAction`) optionally projected by a `ViewPlugin` so `Container` folders spanning multiple plugins can render a `UnifiedFeed`.
_Avoid_: GenericPost, FeedEntry

**VirtualStream**:
A windowed vertical sequence of cards or items that mounts only the active viewport slice and focused item while preserving continuous scroll positioning, viewport-clamped keyboard focus, and optional intra-card sub-item focus.
_Avoid_: VirtualList, InfiniteScroller

**VirtualGrid**:
A windowed multi-column uniform-width card grid that mounts only the active viewport rows and focused row while preserving continuous scroll positioning, row-height maxima across cards, and column-aware keyboard focus.
_Avoid_: CardWrapGrid, MasonryList, VirtualTileWall

**StreamJumpList**:
A per-tab bounded back and forward stack of prior intra-stream focus and scroll positions recorded before quote, ancestor, search, or cross-reference jumps inside a `VirtualStream`, distinct from route-level `RouteHistory`.
_Avoid_: JumpList, ScrollHistory, BackStack

**InlineReplyTree**:
The bounded recursive expansion tree of inline child replies opened beneath cards in a **VirtualStream**, supporting depth-first intra-card focus stepping, level-wise parent/child and same-level sibling traversal, single-branch collapse, and nested **UniversalCard** rail presentation.
_Avoid_: NestedQuoteStack, ReplyMap, ThreadSubtree

**QuoteHoverPreview**:
A transient, read-only floating card overlay anchored near the pointer when hovering an outgoing quote/parent link or incoming reply backlink pill inside a **VirtualStream**, previewing the referenced post or reply without mutating stream layout or expanding an **InlineReplyTree** node.
_Avoid_: HoverPopup, QuoteTooltip, FloatingReplyCard

**ParentQuoteReference**:
An inline quote link or reply backlink pill inside a **QuoteHoverPreview** or **InlineReplyTree** card that points back to the immediate originating or parent card from which that preview or nested reply was opened, visually distinguished so the direct parent–child relation stands out from sibling quotes.
_Avoid_: BackRefHighlight, OriginLinkTag, SelfParentQuote

**StreamSelection**:
A per-tab set of user-marked root cards within a `VirtualStream` targeted for selective stream filtering or multi-card `StreamScreenshot` capture, distinct from single-card keyboard focus.
_Avoid_: CheckedCards, MarkedItems, HighlightSet

**StreamScreenshot**:
A chrome-free offscreen-rendered image of the focused card (including any expanded inline replies and media), a `StreamSelection`, or an entire `VirtualStream` across any participating `ViewPlugin` or `UnifiedFeed`, withholding automatic disk persistence in `PrivateTab`s.
_Avoid_: WindowCapture, ScreenGrab, ViewportDump

**ScreenshotFilenameConfig**:
The user-configurable set of token-expanded filename templates naming saved `StreamScreenshot` files across single-card, `StreamSelection`, and full-stream captures.
_Avoid_: ScreenshotNamingRule, ImageFilenamePattern

**SharedKeybind**:
A cross-plugin keyboard shortcut owned by scry for universal stream navigation, edge alignment, inline reply nesting, media inspection, and draft initiation that applies uniformly across `UnifiedFeed` and every participating `ViewPlugin`.
_Avoid_: DuplicatedStreamKey, GlobalPluginShortcut

**CountPrefix**:
A Vim-style numeric prefix accumulator (`1`–`9` to start, `0`–`9` to append, capped at `99_999`, cancelled by `Escape`) evaluated by `ShellCore` before Stage 1–4 keybind dispatch to parameterize 1-based absolute item jumps (`[count]g`/`[count]G`), relative step counts (`[count]j`/`k`/`J`/`K`/`h`/`l`/`Ctrl+o`/`i`/`n`/`N`/`{`/`}`/tab stepping), and direct 1-based attachment targeting (`[count]e`/`z`/`Z`).
_Avoid_: DigitBuffer, RepeatCounter, VimCount

**RefreshWave**:
A per-tab or per-container in-flight fetch tracker (`done/total`) distinguishing explicit manual refreshes and cold loads (shown on the fixed-width `Refresh` button) from silent background auto-refresh waves (shown on the `Auto` pill) so multi-child containers never flicker between states.
_Avoid_: LoadingSpinnerFlag, GlobalRefreshingBool, RefreshCounter

**StreamCommand**:
A typed domain-neutral stream action (focus stepping, edge alignment, viewport scrolling, `StreamJumpList` traversal, `StreamSelection` toggling, filter-stub toggling, attachment cycling, and media zoom) executed directly by `VirtualStream` on behalf of `UnifiedFeed` and participating `PluginCore`s.
_Avoid_: RawActionString, AppCommand, StreamKeyHandler

**PanelKeybind**:
A keyboard shortcut scoped either exclusively to a specific `DockablePanel` or to any open composer `DockablePanel` in the window so composer controls fire only while a matching panel is open without leaking stream shortcuts onto unrelated tabs.
_Avoid_: RawKeyIntercept, GlobalComposerHook

**UniversalCard**:
A domain-neutral structured card surface arranging header metadata, right-aligned actions, optional single or multi-tile `CardMediaGrid` attachments, body content, and optional nested child cards with consistent width sizing, alternating row backgrounds, and semantic focus or highlight borders across plugins and built-in feeds.
_Avoid_: GenericPost, BaseCard

**CatalogGrid**:
A virtualized 2D uniform-column overview layout mode projecting a stream or board listing into compact **CatalogTile**s with shared 2D keyboard navigation (`h`/`j`/`k`/`l`), toggled via `toggle_catalog` (`V`) without re-fetching feed data.
_Avoid_: GridView, MasonryGrid, CardWall

**CatalogTile**:
A single compact card inside a **CatalogGrid** presenting an optional thumbnail (with media-type badge and sensitive blur), header/author metadata, clamped title and teaser snippet (expanding cleanly for text-only posts), and a stats footer.
_Avoid_: GridCell, ThumbCard, CatalogItem

**CardMediaGrid**:
A 1-to-4 attachment media layout inside a `UniversalCard` supporting per-tile inline expansion, full-resolution zoom, and media-type badges.
_Avoid_: GalleryStrip, AttachmentBox

**CardWidthMode**:
A horizontal sizing rule for stream cards specifying shrink-to-fit width up to an optional cap (`Tight`), a fixed pixel width (`Fixed`), or full stream width (`Expand`).
_Avoid_: CardResizePolicy, HorizontalStretchMode

**CompiledTextMatcher**:
A pre-compiled case-aware literal or regular-expression text matcher shared across stream search bars, quick filters, and content filter engines for Unicode-aware match detection and inline highlight range extraction.
_Avoid_: RawRegex, FilterRegex, SearchPattern

**RichTextSpan**:
A styled inline text run carrying semantic tone, optional interactive link target, emphasis, spoiler state, and search-match highlight state for uniform rich body rendering across **UniversalCard**s and **PluginView**s.
_Avoid_: MarkupToken, StyledChunk, TextFragment

**LinkEmbed**:
An inline third-party link preview card (such as a YouTube video or X post) interleaved inside a **UniversalCard** body beneath the line referencing its URL, governed by a global loading policy (`Off`, `Click-to-Load`, or `Auto-Load`, always `Click-to-Load` with zero disk writes in `PrivateTab`s) and distinct from native post media attachments.
_Avoid_: EmbedCard, LinkPreview, OEmbedWidget

**ThemePreset**:
A named built-in color palette selectable globally for the browser shell or as a `PluginThemeOverride`, and usable as a starting seed for custom semantic color overrides.
_Avoid_: StylePreset, ColorSkin, ThemeSkin

**PluginThemeOverride**:
An optional per-plugin palette preference (either a `ThemePreset` or custom semantic color overrides) that re-themes the active browser window (or content viewport when the sidebar is locked to the global theme) whenever its active tab belongs to that plugin.
_Avoid_: SiteCss, TabSkin

**NavAction**:
A declarative navigation intent returned by URL submission, cross-plugin link activation, or single-instance command-line URL dispatch specifying whether to open a child tab (replacing an empty Blank tab), open in the background, focus an existing matching tab within the same privacy scope, or replace the active tab in-place.
_Avoid_: RouteCommand, OpenPolicy

**IconId**:
A toolkit-agnostic semantic identifier for a UI chrome or action icon backed by a single compile-time Font Awesome Classic Solid SVG asset registry in `scry-core`, rendered natively as vector SVG by `scry-iced` and cached `resvg` textures by `scry-egui` so core view models never embed raw emoji glyphs.
_Avoid_: EmojiGlyph, RawIconStr, SvgPathName

**TabToast**:
A typed, per-tab transient status notification owned by `ShellCore` carrying a semantic tone (`Progress`, `Info`, `Success`, `Warning`, or `Error`), an `IconId`, a concise message, and an optional expiry deadline, rendered uniformly by `BrowserShell` as a bottom-center floating zero-layout-shift overlay pill (and never duplicated into top toolbars) for screenshots, `SavedMedia` exports, clipboard copy confirmations, and plugin feedback.
_Avoid_: StatusString, ScreenshotBanner, ToastTuple

**ToolbarSpec**:
A toolkit-free declarative specification of a view's top toolbar (title, metadata pills, `RefreshWave`, archive controls, icon-and-label buttons, zero-shift fixed-width toggles, semantic badges, and filter inputs) projected once per view and rendered identically by every `BrowserShell` frontend adapter.
_Avoid_: ToolbarBuilder, ChromeRow, ActionStrip

**OriginHttpSession**:
A reusable origin-scoped HTTP transport wrapper used by site plugins that enforces sandbox loopback checks, rate-limiter permitting, browser `User-Agent` parity, `PrivateTab`-aware cookie attachment and `Set-Cookie` ingestion, HTTP/1.1 title-case headers, structured retry backoff, challenge classification, and capped response reading behind a single request boundary.
_Avoid_: SiteHttpClient, PluginFetcher, RawReqwestWrapper

**FlatReplyTree**:
A generic path-keyed inline reply expansion model for chronological discussion views that tracks expanded ancestor chains, prunes collapsed descendants, enforces cycle-safe bounded full-subtree expansion, and produces deterministic view-cache invalidation hashes across plugins.
_Avoid_: ExpandedReplySet, InlineMap, FlatToggleState

**StreamNavigationController**:
A shared keyboard navigation dispatcher handling `CatalogGrid` traversal (`Linear` and `VimGrid` modes, live column calculation, and mutually exclusive `Load More` focus) alongside linear stream stepping, selection filtering, jump lists, and screenshot capture intents across standard plugins.
_Avoid_: KeybindRouter, GridNavHelper, StreamKeyDispatch

**DocumentStore**:
A reusable two-tier local persistence engine instantiated inside each plugin's isolated data directory that enforces `RetentionPolicy` write guards, no-file-on-read invariants, throttled `RollingCache` age and size eviction, eviction-exempt `ThreadArchive` preservation, and local full-text search.
_Avoid_: GlobalDb, SharedPluginStore, GenericCache

**StoreCoordinator**:
A non-blocking persistence coordinator owned by a `PluginCore` that coordinates off-thread local store reads, writes, and statistics refreshes with monotonic generation tokens to reject stale completions and roll back optimistic archive-state updates with a `TabToast` on failure.
_Avoid_: AsyncDbWrapper, PersistenceManager, StoreRunner

**StreamPageSpec**:
A toolkit-free declarative page projection combining a `ToolbarSpec`, optional `AuthRecoveryBanner` and error callouts, and either a `CatalogGrid` or a virtualized flat or recursively nested `UniversalCard` stream emitted once by a plugin and rendered identically across frontends.
_Avoid_: PageViewModel, PluginRenderTree, ScreenDto

**StandardPluginView**:
A generic frontend view adapter that renders any `StreamPageSpec` with full virtualization, per-tab layout caching, strict `PrivateTab` cache eviction, `CatalogGrid`, recursive nested reply rails, font-measured `CardWidthMode::Tight` sizing, and offscreen `StreamScreenshot` rendering.
_Avoid_: DefaultViewAdapter, GenericPluginRenderer, AutoView

**MathInline**:
A `RichTextStyle` variant representing an inline TeX mathematical expression (such as `[math]...[/math]`) formatted into Unicode mathematical typography and rendered inline at normal body font size with italic emphasis.
_Avoid_: InlineTex, InlineFormula

**MathBlock**:
A `RichTextStyle` variant representing a display-mode TeX equation block (such as `[eqn]...[/eqn]`, with an optional `boxed` indicator for `\boxed{...}`) formatted into multi-line Unicode mathematical typography and rendered on a tinted surface distinct from surrounding prose.
_Avoid_: EqnBlock, DisplayTex, FormulaBox

**SystemTray**:
An optional host-OS notification-area resident icon and menu owned by `BrowserShell` (keyed per application identity) that toggles visibility of the application's windows, surfaces non-private unread summaries in its tooltip, and keeps background polling, `WatchedTab` alerts, and local IPC active while windows are hidden, strictly excluding `PrivateTab` and `PrivateWindow` state from all tray text and indicators.
_Avoid_: TrayWidget, StatusBarIcon, BackgroundDaemon

**TrayBehavior**:
The user-configured set of shell preferences governing whether `SystemTray` is shown, whether closing the last browser window hides to `SystemTray` instead of exiting, and whether minimizing hides to `SystemTray` on platforms that report client minimize state.
_Avoid_: TrayConfig, MinimizeFlags, ClosePolicy

**ImageScalingMode**:
The application-wide shell preference governing how expanded static images, `MediaLightbox` images, and oversized static thumbnails are downscaled for display — either off-thread anti-aliased CPU tiling (`TiledCpu`, default) or direct uncapped GPU texture upload (`DirectGpu`).
_Avoid_: FilterQuality, AntiAliasMode, TextureScaling
