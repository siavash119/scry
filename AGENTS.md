# PLAN

- Build a high-performance, robust, panic-free desktop application in Rust using the Iced GUI library to view and interact with the 4chan.org imageboard (and compatible imageboards).
- Provide a modern, clean, dark-mode native interface featuring a Tree Style Tab sidebar, local auto-archiving, multi-thread container merging, selective media downloading, Vim-style navigation, and complete user-configurable settings.
- Ensure the application is 100% stable, offline-capable from local archives, and resilient against network latency or malformed remote API responses.
- Do not make any estimations with regards to styling; always calculate exact values. e.g. do not use average height of posts, average length or width of text, etc.

---

# MILESTONES

1. **[COMPLETED] Basic UI & Tree Style Tab Sidebar**
   - Native Iced application shell with top navigation bar and left sidebar.
   - Hierarchical tab tree supporting leaf tabs, parent tabs, and container tabs.
   - Interactive mouse drag-and-drop tab reordering, cycle-safe nesting, and indentation.
   - Resizable sidebar divider with persistent width clamping (140px - 700px) and double-click reset.
   - Inline tab renaming (`F2`), tab context menus, middle-click tab closure, and hover tooltips for truncated titles.

2. **[COMPLETED] API Parsing & Extensible Multi-Site Architecture**
   - Complete deserialization of 4chan API endpoints: Boards, Catalog, Index, Thread, Archive, and Media.
   - Resilient HTML entity decoding, sanitization, and quote extraction.
   - Abstraction layer (`ChanSite`) supporting 4chan, 8chan/vichan, and custom imageboard APIs.
   - Cache-friendly HTTP engine with `If-Modified-Since` conditional requests and `304 Not Modified` handling.

3. **[COMPLETED] Board Index & Catalog Viewing**
   - Full board index page viewing (`/<board>/<page>`) with OP cards and preview replies.
   - Comprehensive Catalog Grid view (`/<board>/catalog`) matching `https://boards.4chan.org/g/catalog`.
   - Wrapping grid of compact OP teaser cards with proportional thumbnail scaling and reply/image statistics (`R: 123 / I: 45`).
   - Multi-criteria sorting toolbar: Bump Order, Creation Date, Reply Count, and Image Count.
   - Real-time catalog search filtering and 4chan X filter engine integration.
   - Keyboard navigation (`j`/`k`, `g`/`G`, `o`/`Enter`) and quick URL bar shorthand routing.
   - Pagination controls (`◀ Prev`, `Next ▶`, 'p' keybind) that automatically reset scroll position to top.
   - Compact metadata layout placing file information directly under headers.
   - Board-level search and filtering.

4. **[COMPLETED] Thread View, Comment Rendering & Media Playback**
   - Full thread post list rendering with author names, tripcodes, dates, badges, and country flag icons (with emoji fallback).
   - Alternating odd/even post background colors for main posts and nested replies.
   - Subject / title positioned directly above post text content.
   - Interactive quote backlinks (`>>123456`) supporting left-click tree nesting and right-click jump-to-post.
   - Wrapped reply backlinks preventing horizontal overflow on high-activity posts.
   - Full media expansion pipeline with exact aspect-ratio sizing preventing empty letterbox padding.
   - Smart layout: expanded wide images push text underneath, while compact/portrait images keep text side-by-side.
   - Native system player integration for WebM/MP4 video playback and local animated GIF frame playback.
   - Animated GIF playback with frame caching.
   - Three distinct viewing modes: All Posts, Images Only (with next-image auto-selection and scroll preservation), and Gallery Grid.

5. **[COMPLETED] Local Archiving & Reactive Media Pipeline**
   - Structured local archiving of threads, thumbnails, original media, and board indices.
   - Archive-first loading ensuring offline functionality.
   - On-demand media downloads: lightweight thumbnails fetched first, large media downloaded only when expanded.
   - Background thread preservation: thread updates merge new posts without overwriting deleted/ghost posts.
   - Atomic media update tracking and reactive 100ms Iced subscriptions ensuring new images render immediately without scrolling or manual refresh.

6. **[COMPLETED] Merged Container Views**
   - Merging multiple child threads into a single chronological stream sorted by post timestamp.
   - Source thread tags per post and integrated media expansion.
   - Child thread dependency tracking (`merged_container_thread_ids`) automatically invalidating stale caches when child threads are added, removed, or reordered.

7. **[COMPLETED] User Settings & Keybinding Engine**
   - Tabbed settings modal dialog (`Ctrl+,`) organized into 4 distinct tabs: General, Theme & Colors, Keybindings, and Post Filters.
   - Storage directory path selection, auto-archive toggle, auto-update toggle, and font scaling slider.
   - 19 customizable hex color inputs with Dark and Light presets.
   - Fully customizable keybinding engine persisted in `settings.json`.
   - Support for multiple keybindings per action (e.g. `["j", "Down", "PageDown"]` for NavigateNext).
   - Settings UI with comma-separated multi-key entry and conflict resolution.
   - Global and local Vim-style keyboard navigation covering 47 application actions.

8. **[COMPLETED] In-Page Search & 4chan X Regex Filtering**
   - Bottom in-page search bar (`/`) with next/prev navigation (`n`/`N`) and match highlighting.
   - Filter posts input focus (`Ctrl+f`) across board, thread, and container views.
   - Full 4chan X userscript syntax compatibility (`Filter.coffee` / `Filter-guide.html`): `/pattern/flags; [boards:g,v;] [op:only|no;] [file:only|no;] [highlight]` and exact string matching for Unique ID, MD5, and Post Number.
   - Dedicated "Post Filters" settings tab with filter category dropdown menu (`pick_list`) and multiline text editor (`text_editor`).
   - Line-by-line rule processing with `#` comment support, auto-compilation, and live hiding/highlighting across board, thread, and container views.
   - Keyboard post navigation (`j`/`k`, `g`/`G`, `o`, `e`) seamlessly skips filtered posts.
   - Board index refresh and page loading automatically selects the first visible thread/post rather than defaulting to filtered posts.

9. **[UPCOMING] Posting & Captcha Integration**
   - Floating quick post form with sage, spoiler, subject, and file attachment support.
   - Manual captcha challenge entry and automated solver integration.

---

# RULES

1. **Program Stability:** The application must never crash or panic under any circumstances. Always validate UTF-8 byte/character boundaries when slicing text, use saturating arithmetic, verify directory existence before I/O, and defensively handle missing or corrupted files.
2. **API Flexibility:** Default to the 4chan API (https://github.com/4chan/4chan-API), but structure all client, endpoint, and model abstractions so that adding other imageboards (e.g. 8chan/vichan) requires zero architectural redesign.
3. **Local Archiving & Offline-First:** Every viewed board and thread must be archived locally in original JSON format. Viewing views must check local storage first before hitting remote endpoints.
4. **Vim-Style & Configurable Keybindings:** Maintain comprehensive Vim-style keybindings for all navigation, expanding, posting, filtering, and tab management. All keybindings must be user-configurable in `settings.json` and support multiple triggers per action.
5. **Rigorous Testing:** Every endpoint parser, model function, command mapper, and UI component workflow must have automated tests using real reference data saved in `tests/fixtures/`. Run `cargo test` and `cargo check --all-targets` before declaring any task complete.
6. **Preserve UI Scroll State & Layout:** Never reset scroll position or collapse tree branches unless explicitly commanded by the user or upon board page navigation/refresh.
7. **Progress Documentation:** Record detailed technical progress reports in the `progress_reports/{YYYYMMDD}-{title}.md` directory for all major architectural changes and bug fixes.
8. **Asynchronous Non-Blocking I/O:** All HTTP requests, media downloads, and disk writes must run in background threads or Tokio tasks without ever freezing the main GUI thread.

---

# FEATURES

### 1. Tab Tree & Sidebar Navigation
- **Hierarchical Tree Style Tabs:** Vertical tab sidebar on the left supporting unlimited parent-child nesting depth (visual depth indentation at 12px per level).
- **Sidebar Header Controls:**
  - URL / Board input at top of sidebar (`Ctrl+l`) with enter button.
  - Quick action buttons directly beneath the URL input: `💾 Archive` (opens local archive explorer) and `⚙ Settings` (opens user preferences modal).
- **Dynamic Window Title:** Window title automatically synchronizes to `rschan - {current tab title}` based on the active tab.
- **Container / Folder Tabs:** Dedicated container tabs that group related threads or boards, displaying folder icons (`📁 ▶` / `📁 ▼`) and uncollapsing on new child additions.
- **Branch Collapse & Expand:** Collapse or expand any tab subtree via arrow icons or keyboard shortcuts (`ArrowLeft` to collapse, `ArrowRight` to expand).
- **Tab Hierarchy Manipulation:**
  - Indent tab to make it a child of the preceding tab (`Ctrl+]`, `Ctrl+ArrowRight`, `Ctrl+Right`, `Alt+ArrowRight`, `Alt+Right`).
  - Outdent tab to promote it up one hierarchy level (`Ctrl+[`, `Ctrl+ArrowLeft`, `Ctrl+Left`, `Alt+ArrowLeft`, `Alt+Left`).
  - Move tab up or down among siblings (`Ctrl+Shift+Up`, `Ctrl+Shift+Down`, `Alt+Up`, `Alt+Down`).
- **Interactive Mouse Drag-and-Drop:**
  - Draggable handle (`⠿`) per tab entry.
  - Real-time drop position indicators: `▲ Insert before`, `▼ Insert after`, and `■ Insert into container`.
  - Recursive drag: moving a parent tab automatically moves all of its descendants with it.
  - Cycle prevention: blocks dropping any ancestor tab into its own child branch.
- **Inline Tab Renaming:**
  - Rename any tab inline (`F2` shortcut or context menu).
  - Automatically captures and focuses input (`TAB_RENAME_INPUT_ID`), commits on `Enter`, and cancels on `Escape`.
- **Right-Click Tab Context Menus:**
  - Rename Tab, Close Tab, Close Other Tabs, Close Descendant Tabs, Add New Tab, and Add New Container.
- **Middle-Click Tab Closure:**
  - Middle-clicking (scroll wheel press) anywhere on a tab row immediately closes that tab.
  - Automatically switches to the next available visible tab if the active tab was closed.
- **Resizable Sidebar:**
  - Draggable 5px vertical divider between sidebar and main content.
  - Clamped width between 140px and 700px.
  - Double-click divider to reset to the default 250px.
  - Preserves scroll positions across both sidebar and content during resize.
- **Smart Title Truncation & Hover Tooltips:**
  - Dynamically calculates available width (factoring depth, grab handle, unread badge, and expand arrow).
  - Truncates overflowing titles with an ellipsis (`…`).
  - Hovering the mouse over a truncated tab displays the complete, un-truncated title in a tooltip popup.
- **Unread Post Counters & Badge Lifecycle:**
  - Tracks new unread replies per thread with a highlighted badge (`+N`).
  - Cumulative unread badge on collapsed container tabs (`[N]`).
  - Scrolling to the bottom of a thread clears the unread counter automatically.
- **Duplicate Tab Blink & Flash Animation:**
  - Attempting to open an already-open thread (via `Ctrl+g`, middle-click, or Ctrl-click in Catalog, Board Index, or Archive views) preserves the current view without changing active focus.
  - Automatically triggers a 3-cycle visual flash/blink on the target tab in the tab tree sidebar (alternating between accent background and match highlight border) to immediately draw the user's attention to where it is already open.
- **Session Persistence:**
  - Automatically saves the complete tab tree structure, active tab ID, and collapse states to `dirs::data_local_dir()/rschan/tab_tree_session.json`.
  - Restores the entire session seamlessly on application launch.

### 2. Navigation Bar & Quick URL Bar
- **Toolbar Navigation:** Back (`←`), Forward (`→`), Manual Refresh (`🔄`), and Board Page Navigation (`◀ Prev`, `Next ▶`).
- **Smart URL Bar (`Ctrl+l`):**
  - Instant focus via `Ctrl+l` (unhiding the bar if hidden).
  - Supports full URLs (`https://boards.4channel.org/g/thread/110180341`), board paths (`/g/`, `g`), or thread shorthands (`g/110180341`, `/g/110180341`).
- **Settings Button (`⚙ Settings`):** One-click access to the preferences modal.

### 3. API Parsing & Multi-Board Architecture
- **Complete 4chan API Support:**
  - Boards catalogue (`/boards.json`).
  - Full board catalog (`/catalog.json`).
  - Index pages (`/<board>/<page>.json`).
  - Individual threads (`/<board>/thread/<no>.json`).
  - Board archives (`/<board>/archive.json`).
  - Static assets and media URLs (`i.4cdn.org`, `s.4cdn.org`).
- **HTML Sanitization & Entity Decoding:** Decodes numeric and named HTML entities (`&quot;`, `&#039;`, `&gt;`, `&lt;`, `&amp;`), formats line breaks, and extracts quote references (`>>123456`).
- **Extensible Site Engine:** Modular `ChanSite` endpoint configuration designed to support 8chan/vichan, LynxChan, and custom imageboard endpoints.
- **Conditional HTTP Caching:** Sends `If-Modified-Since` headers matching cached file timestamps and handles `304 Not Modified` responses to conserve bandwidth.

### 4. Local Storage & Thread Archiving
- **Offline-First Storage Engine:**
  - Defaults to `dirs::data_dir()/rschan/archives/` for `archive.db` and local archive folders (configurable in settings).
  - Thread JSON: `{storage}/{board}/{YYYY-MM of OP}/{thread_no}/thread.json`.
  - Thumbnails: `{storage}/{board}/{YYYY-MM of OP}/{thread_no}/thumbnails/{tim}s.jpg`.
  - Original Media: `{storage}/{board}/{YYYY-MM of OP}/{thread_no}/{tim}{ext}`.
  - Board Index Archives: `{storage}/{board}/{year-month}/index/`.
  - Country Flag Icons: `{storage}/flags/{code}.gif`.
- **Local SQLite Archive Database (`archive.db`):**
  - High-performance SQLite database (`rusqlite`) storing metadata for all locally archived threads in WAL mode.
  - Indexed fields: board, thread_no, OP creation timestamp, last modified / bump timestamp, subject, clean comment, author, tripcode, replies count, images count, sticky, closed, dead, OP media information (tim, filename, ext, dimensions, size, md5), relative folder path, thumbnail existence flag, and full-resolution media existence flag.
  - CLI rebuild/rescan command (`rschan rescan` / `rschan rebuild-db`) to scan storage directories, parse JSON archives, verify media files on disk, and update the database with transaction batching.
- **Preservation of Deleted Posts:** Merging remote thread updates into local archives preserves posts that were deleted on the remote imageboard.
- **Selective On-Demand Media Downloading:**
  - Automatically downloads lightweight thumbnails for fast scanning.
  - Large full-resolution images and videos are only downloaded when explicitly expanded or played by the user.
- **Real-Time Reactive Media Sync:**
  - Atomic background download tracking (`ACTIVE_DOWNLOAD_COUNT` and `MEDIA_UPDATED`).
  - Active 100ms Iced subscription (`MediaDownloadTick`) triggers an immediate re-render when an image finishes writing to disk, popping in newly downloaded images in real-time without user scrolling or manual refreshing.

### 5. Board Index View
- **Card-Based Index Stream:** Lists all active threads on a board page with OP card and recent preview replies.
- **Full-Width Header Layout:** OP and reply headers stretch across the entire card width; file information (`📁 name.ext (WxH)`) sits snugly (1px) directly underneath.
- **Media Alignment:** Image thumbnails align to the left; post titles and comment bodies align on the right.
- **Pagination & Scroll Pinning:** Page navigation (`◀ Prev`, `Next ▶`, 'p') and manual refresh (`🔄`, 'r') immediately scroll the view back to the top `(0.0, 0.0)`.

### 6. Board Catalog Grid View
- **Responsive Wrapping Card Grid:** Visual grid of compact teaser cards (`row.wrap()`) with smooth scrolling and high information density.
- **Local Thumbnail Sizing:** Proportional scaling (up to 150x150) from cached archives with offline fallback.
- **Teaser Statistics & Badges:** `R: <replies> / I: <images>` counts, sticky (`📌`), and closed (`🔒`) indicators.
- **Multi-Sort Toolbar:** Instant switching between Bump Order, Creation Date, Reply Count, and Image Count with active highlights.
- **Search & Filter Synchronization:** Integrated search bar and 4chan X filter engine hiding matching threads in real time.
- **Full Keyboard Navigation:** `j`/`k` grid stepping, `g`/`G` bounds snapping, and `o`/`Enter` thread opening.
- **Seamless View Switching:** One-click toggle between `📋 Catalog` and `📌 Index` view, plus URL bar shorthand parsing (`/g/catalog`, `g/catalog`).

### 7. Thread View & Reading Experience
- **Detailed Post Cards:**
  - Post number (`#123456`), author name, tripcode (`ACCENT_GREEN`), date/time, and OP badge.
  - Country flags: 16x11 GIF loaded from local archive with regional indicator Unicode emoji fallback and tooltip.
  - Subtle alternating odd/even post backgrounds (`BG_CARD` vs `BG_CARD_ALT`) for high readability.
  - Post subject title (`post.sub`) positioned directly above the post comment body text.
- **Smart Image Expansion & Aspect-Ratio Scaling:**
  - Proportional fitting: `calculate_expanded_image_size` fits both available width and height simultaneously to eliminate empty letterbox voids.
  - Dynamic layout pushdown:
    - Wide images (>55% card width or leaving <300px for text) push the post text directly underneath the expanded image.
    - Compact, small, or tall portrait images keep text side-by-side on the right.
- **Interactive Syntax-Highlighted Comments:**
  - Selectable text editor with `ChanHighlighter`.
  - Greentext quotes rendered in green (`ACCENT_GREEN`).
  - Quote backlinks (`>>123456`) rendered in accent blue.
  - Web URLs (`http://`, `https://`) highlighted in accent blue and clickable to launch directly in the default system web browser via native OS handlers (`xdg-open` / `open` / `cmd /C start`).
- **Interactive Quote & Reply Backlinks:**
  - Left-click on `>>123456`: inlines and nests the quoted post directly inside the card in a tree structure.
  - Right-click on `>>123456`, reply backlinks, or nested reply post numbers: jumps directly to and centers the referenced post in the viewport.
  - Cross-thread (`>>>/g/123456`) and cross-board (`>>>/v/`) links automatically open target threads/boards in sibling tabs.
- **Wrapping Reply Backlinks:**
  - Reply backlinks (`Replies: >>123456 ...`) wrap onto multiple lines (`row.wrap().vertical_spacing(4)`), preventing horizontal card overflow on popular posts.
- **Recursive Post Nesting:**
  - Quoted posts can be expanded infinitely down the quote tree.
  - Alternating nested post background colors (`BG_INPUT` vs `BG_INPUT_ALT`).
  - `c` shortcut (`TogglePostNesting`): toggles nesting all replies and quotes for the selected post.
  - Unnesting quotes/replies collapses only the nested branch and never collapses the post's own expanded image.
- **High-Performance Large Thread Architecture:**
  - Precomputed O(1) reply backlink map (`HashMap<u64, Vec<u64>>`) eliminating O(N²) comment scanning and enabling 60 FPS 16.9ms rendering across 2,000+ post mega-threads (e.g. `/pol/ 545472844`).
  - Active-window comment buffer pre-allocation reducing initial tab switch latency to <15ms with zero UI freeze.
  - 100% exact native post heights without spacers, ensuring jitter-free, pixel-perfect `j`/`k` navigation and smooth scrollbar tracking.
- **Thread Viewing Modes:**
  - **All Posts:** Normal linear thread reading.
  - **Images Only (`i`):** Filters to only posts containing media.
    - Toggling ON scans forward to select the next image post and scrolls it into view.
    - Toggling OFF preserves the currently selected post in view as text posts expand back.
  - **Gallery Mode (`v`):** Grid view displaying all thread images with catalog-style navigation and rich media information.
    - Card selection: clicking cards or using `j`/`k` steps through gallery cards with accent border highlights and auto-scrolling (`gallery_post_card_id`).
    - Keybinding parity with catalog: `j`/`k` stepping, `g`/`G` top/bottom bounds, `o`/`Enter` or `O` to open media in default application.
    - Direct actions: `↗ Open` button to launch media in system viewer (`xdg-open` / `open` / `cmd /C start`), `💬 Post` button to switch to thread view focused on that post.
    - Rich media metadata: original filename with extension, dimensions (`WxH`), formatted filesize (`1.42 MB`), post number `#1234567`, author name, timestamp, and local cache status (`💾 Local` vs `🖼 Thumbnail`). Video (`▶ WEBM`, `▶ MP4`), GIF (`▶ GIF`), and spoiler indicators.
- **Auto Thread Updater:**
  - Configurable periodic background auto-refresh (default 30 seconds).
  - Seamless background update without interrupting active scrolling or typing.

### 8. Media Playback & Video Integration
- **Direct Local File Playback:** Videos are downloaded directly to local storage and launched via native system media players (MPV, VLC, OS default players via `xdg-open` / `gio` / `cmd` / `open`), eliminating the need for an in-process HTTP streaming proxy server.
- **WebM & MP4 Video Support:** Automatic video detection, container badges (`▶ WEBM`, `▶ MP4`), and zero-latency hardware-accelerated playback through native OS media handlers.
- **Animated GIF Loop Playback:** Decodes GIF frames, manages frame delays, and renders smooth continuous animations with local caching.
- **Keyboard Media Controls:** Play/Pause (`Space`), Mute (`m`), and external viewer open (`O`).

### 9. Merged Container Views
- **Multi-Thread Merging:** Combines all descendant child threads of a container into a unified chronological view.
- **Chronological Sorting:** Posts from multiple distinct threads sorted by timestamp.
- **Source Thread Tagging:** Each post card displays a badge indicating its originating board and thread number.
- **Full Media Parity:** Inherits full thumbnail resolution, media expansion, and comment formatting.
- **Recursive Reply Nesting:** Full parity with thread view:
  - Interactive reply backlinks row (`Replies: >>123456 ...`) on each merged post card.
  - Left-click quotes or backlinks to nest replies recursively in a tree structure within the container.
  - Right-click to center/jump to quoted posts.
  - `c` shortcut (`TogglePostNesting`) toggles nesting all replies and quotes for the selected container post.
  - Interactive selectable comment text editor with `ChanHighlighter`.
- **Child Thread Cache Invalidation:** `merged_container_thread_ids` dependency tracking detects when child threads are added, removed, or moved into the container and automatically rebuilds the stream.
- **Bi-Directional Read/Unread Synchronization:** Scrolling through or focusing posts in a merged container dynamically tracks the highest post read for each originating thread, automatically decrementing unread counts on both the child thread tabs and the cumulative container badge (`[N]`). Reaching the bottom of the container clears all child unread counters.

### 10. User-Configurable Keybinding Engine
- **Data-Driven Architecture:** All 52 application commands mapped via string keys in `settings.json`.
- **Multi-Keybind Support:** Multiple shortcut chords can trigger the same action (e.g. `["j", "Down", "PageDown"]` for `navigate_next`).
- **Key Chord Normalization:** Parses single keys, arrow keys, function keys, and modifiers (`Ctrl`, `Alt`, `Shift`, `Ctrl+]`, `Alt+Up`, `Escape`, `F2`).
- **Conflict Resolution:** Rebinding an action removes old keys from other actions and cleanly overrides defaults without zombie fallback triggers.
- **Vim Navigation Defaults:**
  - Post Navigation: Next post (`j`), Prev post (`k`), Next nested reply (`J`, `Shift+j`), Prev nested reply (`K`, `Shift+k`), Top of thread (`g`), Bottom of thread (`G`).
  - Jump List Navigation: Jump backward (`Ctrl+o`), Jump forward (`Ctrl+i`) across up to 100 recorded jumps per view.
  - View Scrolling: Scroll selected to top (`t`), bottom (`b`), page up (`Ctrl+u`, `PageUp`), page down (`Ctrl+d`, `PageDown`), line scroll (`ArrowUp`/`ArrowDown`).
  - Opening & Expanding: Open selected (`o`, `Enter` - expands image inline when nested reply selected), Open thread in background (`Ctrl+g`, middle-click, Ctrl-click), Expand media (`e`), Expand all media (`E`), Open image in external viewer / visit nested reply in thread (`O`, `Shift+o`).
  - Tab Management: Cycle next/prev tab (`Ctrl+Tab`, `Ctrl+Shift+Tab`), New tab (`Ctrl+t`), New container (`Ctrl+Shift+t`, `Ctrl+n`), Close tab (`Ctrl+w`), Toggle sidebar (`Ctrl+b`).
  - Tab Hierarchy & Tree Navigation: Indent (`Ctrl+]`, `Ctrl+Right`, `Alt+Right`), Outdent (`Ctrl+[`, `Ctrl+Left`, `Alt+Left`), Move tab up/down (`Ctrl+Shift+Up`/`Down`, `Alt+Up`/`Down`), Switch to parent tab (`Alt+p`, `Alt+h`), Switch to child tab (`Alt+c`, `Alt+l`), Switch next sibling (`Alt+j`, loops), Switch prev sibling (`Alt+k`, loops).
  - Tree State: Collapse branch (`ArrowLeft`), Expand branch (`ArrowRight`), Rename tab (`F2`).
  - App Overlays: Open in-page search (`/`), Focus filter posts input (`Ctrl+f`), Search next/prev (`n`/`N`), Open settings (`Ctrl+,`), Focus URL bar (`Ctrl+l`), Open local archive (`Ctrl+Shift+a`), Archive board dropdown (`B`, `Shift+b`), Archive rescan (`R`, `Shift+r`), Archive full media filter (`F`, `Shift+f`), Close overlay (`Escape`).
  - View Toggles: Cycle catalog sort (`s`), Toggle images only (`i`), Toggle gallery (`v`), Toggle root post nesting (`c`), Toggle sub-post nesting (`C`, `Shift+c`), Toggle auto-update (`u`), Video mute (`m`), Play/pause (`Space`).
  - Font Sizing: Increase font (`Ctrl+=`, `Ctrl++`), Decrease font (`Ctrl+-`), Reset font (`Ctrl+0`).

### 11. User Settings Modal
- **Tabbed Settings Architecture:** Organized into 4 distinct tabs: `⚙ General`, `🎨 Theme & Colors`, `⌨ Keybinds`, and `🔍 Post Filters`.
- **Storage Directory Management:** Custom local archive directory path input, active path confirmation, and reset-to-default button.
- **General Preferences:** Toggle auto-archive for viewed threads, toggle auto-update timer for active threads.
- **Theme & Color Management:** Dark, Light, and Custom theme presets with 19 configurable hex color inputs.
- **Dynamic Font Scaling:** Post font scale slider / buttons (ranging 0.6x to 2.5x) with immediate proportional scaling across all post elements.
- **Keybindings Configuration UI:**
  - Comprehensive action list with editable text inputs.
  - Dedicated string buffer supporting natural comma-separated entries (`j, Down, s`) without input resets.
  - `↺ Reset Keybindings to Default` button.
- **4chan X Post Filters UI:**
  - Dropdown selector (`pick_list`) covering all 14 filter types: General, Comment, Subject, Name, Tripcode, Unique ID, Post Number, Pass Date, Capcode, Country Flag, Filename, Dimensions, Filesize, and Image MD5.
  - Full multiline text editor (`text_editor`) with line-by-line parsing, cursor positioning, and `#` comment support.
- **Auto-Persistence:** All settings and filter rules immediately serialize to `dirs::preference_dir()/rschan/settings.json`.

### 12. In-Page Search & Post Filtering
- **Bottom Search Overlay (`/`):**
  - Non-intrusive floating search bar at the bottom of the screen.
  - Real-time regex query matching across post numbers, author names, subjects, and comment text.
  - Match Navigation: Jump to next match (`n`, `Enter`) and previous match (`N`, `Shift+n`).
  - Match Highlighting: Highlights card borders and displays yellow `MATCH` badges.
  - Overlay Dismissal: `Escape` closes the search bar and clears highlights.
- **Filter Posts Input (`Ctrl+f`):**
  - Instantly focuses the filter posts/threads input at the top of board, thread, and container views.
- **4chan X Compatible Regex & String Filters:**
  - Full syntax compatibility with 4chan X userscript syntax: `/pattern/flags; [options...]`
  - Exact string matching for Unique ID, MD5, and Post Number when entered without slashes.
  - Rule options supported: `boards:a,b,c;`, `exclude:x,y;`, `op:only;`, `op:no;`, `file:only;`, `file:no;`, `type:field1,field2;`, and `highlight`.
  - Navigation skipping: `j`/`k`, `g`/`G`, `o`, and `e` automatically skip posts hidden by filter rules.
  - Board index refresh and page navigation automatically selects the first visible thread/post rather than defaulting to filtered posts.

### 13. Posting & Captcha Integration (Architecture Ready)
- **Floating Quick Post Form:** Floating modal form for composing posts with sage, subject, name, tripcode, comment text, and image attachment.
- **Spoiler & File Options:** Image spoiler tagging and file size validation.
- **Captcha Handling:** Manual captcha image display and input field, with hook architecture for automated solver integration.

---

# REFERENCES

- **4chan API Documentation:** https://github.com/4chan/4chan-API
- **4chan Image & Static Endpoints:** https://github.com/4chan/4chan-API/blob/master/pages/Endpoints.md
- **8chan / Vichan API Reference:** https://github.com/andrewmd5/8chan/
- **4chan X Userscript Reference:** https://github.com/ccd0/4chan-x
- **Iced GUI Library Documentation:** https://docs.rs/crate/iced/latest
- **Iced Book & Architecture Guide:** https://book.iced.rs/
- **Iced Futures & Subscription Streams:** https://docs.rs/iced_futures/latest/iced_futures/
- **Reqwest HTTP Client:** https://docs.rs/reqwest/latest/reqwest/
- **Tokio Asynchronous Runtime:** https://docs.rs/tokio/latest/tokio/
- **Image-rs Image & GIF Decoding:** https://docs.rs/image/latest/image/
