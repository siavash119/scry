# UI & View Specifications (Framework-Agnostic)

This document defines the complete visual layout, component hierarchy, theme tokens, view behaviors, and interactive workflows of `rschan`. It is written so the entire GUI can be implemented or ported to **any GUI framework** while preserving 100% functional and visual parity.

---

## 1. Theme & Color System (`AppPalette`)

All UI components derive their colors dynamically from an active `AppPalette` struct containing **19 semantic color tokens**. No view may hardcode colors.

| Token Name | Dark Preset (`"dark"`) | Light Preset (`"light"`) | Semantic Usage |
| :--- | :--- | :--- | :--- |
| `bg_base` | `#101216` | `#f5f6fa` | Root window & main content canvas background |
| `bg_surface` | `#171922` | `#ffffff` | Sidebar, top toolbars, and modal surface background |
| `bg_card` | `#1f222e` | `#eef0f6` | Even-indexed post cards, catalog cards, standard toolbar buttons |
| `bg_card_alt` | `#1a1c27` | `#e4e7f0` | Odd-indexed post cards |
| `bg_card_hover` | `#272a39` | `#dce0eb` | Hovered buttons, cards, and interactive rows |
| `bg_input` | `#13141c` | `#e6e9f2` | Text inputs, pill badges, disabled buttons, even nested replies |
| `bg_input_alt` | `#171923` | `#dce0eb` | Odd-indexed nested replies |
| `border_color` | `#2b2f40` | `#c8cede` | Standard card, button, and toolbar dividers (1px) |
| `border_subtle` | `#212534` | `#d8ddeb` | Unfocused text inputs, disabled button borders, nested reply borders |
| `accent` | `#4c72d6` | `#2f56b8` | Active tab indicator, focused card border, active toggle buttons, quote links |
| `accent_hover` | `#5d83e7` | `#244496` | Hovered active toggle buttons and primary actions |
| `accent_green` | `#5ea832` | `#388218` | Greentext (`>quote`), author tripcodes, unread post badges (`+N`) |
| `accent_orange` | `#df7b28` | `#c96618` | Warning badges, sticky indicators |
| `danger` | `#cf4343` | `#c23232` | 404 dead badges, delete actions, regex error indicators |
| `danger_hover` | `#e05353` | `#a82525` | Hovered destructive buttons |
| `text_primary` | `#f0f2f5` | `#1a1c24` | Body text, titles, active button labels |
| `text_secondary` | `#9aa1b5` | `#555b6e` | Subtitles, pill labels, inactive toggle button text, metadata |
| `text_muted` | `#676d82` | `#80879c` | Timestamps, placeholders, disabled text, unfocused post numbers |
| `match_highlight` | `#eaa526` | `#f0b030` | Search match borders, `MATCH` badges, duplicate tab blink border |

---

## 2. Root Application Shell Layout

The root window (`1280x840` default, dynamic title `"rschan - {active_tab_title}"`) is organized as a layered stack:

1. **Base Layer (Horizontal Row):**
   - **Left Sidebar (Conditional on `sidebar_visible`):** Fixed width `settings.sidebar_width` (default `250px`, clamped `[140px, 700px]`).
   - **Resizable Divider (Conditional on `sidebar_visible`):** `5px` wide full-height interactive bar (`border_color` normally, `accent` while dragging). Dragging resizes the sidebar; double-clicking resets width to `250px`.
   - **Main Content Area (Fill Remaining Width & Height):** Renders the active tab's view wrapped in a `PageLayout` (Top `Toolbar` + Scrollable Body + Conditional Bottom `SearchBar`).
2. **Overlay Layer (Conditional):**
   - **Settings Modal (`settings_modal.is_open`):** Centered `780px` wide modal (`SettingsModal::view`) over a semi-transparent dark backdrop (`rgba(0, 0, 0, 0.7)`).

---

## 3. Unified Top Bar & Toolbar Component (`Toolbar`)

Every main view (`BoardView`, `CatalogView`, `ThreadView`, `ContainerMergedView`, `ArchiveView`) uses a standardized full-width top toolbar (`bg_surface`, `1px` `border_color`, `12px` padding, `8px` item spacing):

- **Left Items:** Navigation back buttons, View Title (`18px`, `text_primary`), Pill Badges (`12px`, `text_secondary`, `bg_input`, `1px` `border_color`, `4px` radius, `[4, 8]` padding), and view-switcher buttons.
- **Spacer:** Flexible horizontal fill (`Length::Fill`).
- **Right Items:** View mode / sort toggle buttons, Filter Input (`240px` fixed width, ID `"filter_posts_input"`, focused via `Ctrl+f`), Refresh button, and Auto-Update toggle.

### Standard Toolbar Button Styles
All toolbar buttons use `[4, 8]` padding, `12px` font size, `1px` border width, and `4px` border radius:
1. **Normal Button (`toolbar_button`):**
   - Idle: `bg_card` background, `border_color` border, `text_primary` text.
   - Hovered: `bg_card_hover` background, `accent` border, `text_primary` text.
2. **Toggle Button (`toolbar_toggle_button`):**
   - Active (`is_active == true`): `accent` background & border (`accent_hover` on hover), `text_primary` text.
   - Inactive (`is_active == false`): `bg_card` background, `border_color` border, `text_secondary` text (transitions to `bg_card_hover` background, `accent` border, `text_primary` text on hover).
3. **Disabled Button (`toolbar_disabled_button_style`):**
   - `bg_input` background, `border_subtle` border, `text_muted` text, non-interactive.
4. **Refresh Button (`toolbar_refresh_button`):**
   - Displays `"🔄 Refresh"` using Normal Button style when idle, or `"🔄 Refreshing..."` using Active Toggle style while a network fetch is in flight.

---

## 4. Tree Style Tab Sidebar (`bough_iced::Sidebar` / `src/gui/components/sidebar.rs`)

### Header Controls
1. **Navigation & URL Bar (`28px` `NAV_BOX_HEIGHT`, `SIDEBAR_URL_INPUT_ID`):** Compact horizontal bar `[◀][▶][URL input…][→]`:
   - `◀` Back (`SidebarMessage::NavigateBack`, `Alt+[`) and `▶` Forward (`SidebarMessage::NavigateForward`, `Alt+]`) buttons step through the active tab's per-tab `RouteHistory` (disabled via `toolbar_disabled_button_style` when `can_go_back` / `can_go_forward` is false).
   - URL / Shorthand input focused via `Ctrl+l` (or `Ctrl+t` / `Ctrl+Alt+t` / `Ctrl+n` / `Ctrl+Alt+n`), paired with a `"→"` submit button (`accent` background). Submitting a URL or replacing a tab's route in-place (`open_or_replace_blank`, Board pagination, `Board <-> Catalog`, Archive board filter) pushes the prior route onto that tab's `RouteHistory`.
2. **Quick Action Row:** Equal-width (`FillPortion(1)`) buttons directly below the URL input configured via `SidebarHeaderButton<A>` plus the built-in `🕓 History` toggle:
   - `💾 Archive` (`SidebarMessage::HeaderAction(RschanSidebarAction::OpenArchives)` — opens Local Archive Explorer tab)
   - `🕓 History` (`SidebarMessage::ToggleHistory` — toggles the inline `"RECENTLY CLOSED"` or `"🕶️ RECENTLY CLOSED PRIVATE"` panel listing up to 100 closed windows and 100 closed tabs with one-click reopen, per-entry `✕` delete, and `Clear` / `Clear All` buttons)
   - `⚙ Settings` (`SidebarMessage::HeaderAction(RschanSidebarAction::OpenSettings)` — opens Settings Modal)

### Hierarchical Tab Rows
Rendered from `tab_tree.flatten_visible()` inside a vertical scrollable (headed by `"TABS"` in regular windows or `"🕶️ TABS [PRIVATE]"` in Private Windows):
- **Indentation:** `depth * 12px` left spacer.
- **Row Structure:**
  - Collapse/Expand indicator (`▶` if collapsed, `▼` if expanded; shown if `has_children || is_container`), plus `🕶️ ` prefix when `tab.is_private` is true.
  - Title text (`13px`, single-line with native `Ellipsis::End` truncation).
  - Unread badge (`+N` or `+N (M You)`) or red `404` pill if `is_dead`.
- **Interactions:**
  - **Left-click:** Selects tab (without resetting scroll position or triggering an automatic network refresh). Dragging `>= 5px` while holding the left mouse button initiates tab drag-and-drop.
  - **Middle-click:** Closes tab immediately (selecting next sibling, or parent if no siblings remain).
  - **Right-click:** Opens inline context menu (`Rename Tab (F2)`, `Move Up`/`Move Down`, `Indent`/`Outdent`, `🕶️ New Private Tab`, `🕶️ New Private Window`, `↗ Move to New Window`, `Close Tab`).
  - **Inline Rename (`F2`):** Replaces title with focused text input (`TAB_RENAME_INPUT_ID`); commits on `Enter`, cancels on `Escape`.
  - **Intra-Window & Cross-Window Drag-and-Drop / Tear-Off:** Shows visual drop indicators (`▲ Insert before`, `▼ Insert after`, `■ Move into folder`), a top drag banner with `"↗ New Win"` and `"Cancel ✕"`, and a root drop zone at the bottom of the list. Dropping onto another open window's sidebar merges the dragged tab subtree into that window's `TabTree`; releasing a dragged tab outside the sidebar tears the subtree off into a newly spawned application window.
  - **Hover Tooltip:** Only displayed when the tab title exceeds available character capacity (calculated from sidebar width minus depth indent and badges).
  - **Duplicate Tab Blink:** Attempting to open an already-open thread in the background triggers a 700ms (3-cycle) visual blink on that tab row (`accent` / `match_highlight`).

---

## 5. Content Views

All content view scrollables enable **native middle-click autoscrolling** (`.auto_scroll(true)`).

### 5.1 Board Index View (`BoardView`, ID `"board_scrollable"`)
- **Toolbar:** Title `"/{board}/ - Board Index"`, `"Page {N}"` pill, `📋 Catalog` button, `💾 Archive` button, Filter input, `◀ Prev` button (disabled on Page 1), `Next ▶` button, Refresh button.
- **Body:** Vertical stream of thread containers (`8px` spacing, `12px` padding). Each thread container shows:
  - **OP PostCard:** Full-width header, stats pill (`💬 {replies}  🖼 {images}`), `Open Thread →` button (left-click opens in current/child tab; middle-click opens in background), file metadata line directly under header (`1px` gap), thumbnail on left, subject and comment on right.
  - **Collapsible OP Comment (`CollapsibleComment`):** OP post comments are measured against the exact available card width at layout time and capped by default at `op_comment_max_height * post_font_scale` (default `180px`, configurable in Settings → General) with overflow clipped (`renderer.with_layer` + cursor hit-test masking). Only when an OP comment's laid-out height exceeds the cap, a `▼ Show Full Post` / `▲ Collapse Post` toggle button is rendered beneath the comment (also toggleable via `c` for the focused OP card or `C` for all OP cards in the view). Collapsing an expanded OP comment schedules a post-layout bounds check (`pending_collapse_check_path` -> `CollapseBoundsResolved`) that scrolls the card back into view (`+12px` top inset) if the card's top edge had scrolled above the viewport, while leaving scroll position unchanged if the collapsed card is already visible.
  - **Preview Replies:** Indented (`24px` left) compact `PostCard`s for the thread's recent replies (untruncated).
  - **Inline Media Expansion:** Clicking any OP or preview reply thumbnail expands/collapses the full media inline within the Board View.

### 5.2 Catalog Grid View (`CatalogView`, ID `"catalog_scrollable"`)
- **Toolbar:** Title `"/{board}/ - Catalog"`, `"{N} threads"` pill, `📌 Index` button, 4 Sort Toggle Buttons (`Bump Order`, `Creation Date`, `Reply Count`, `Image Count`), Filter input, Refresh button.
- **Body:** Responsive wrapping grid (`row.wrap()`, `12px` spacing, `16px` padding) of fixed `180x260px` teaser cards:
  - Centered proportional thumbnail (fitted within `150x150px`), sticky `📌` / closed `🔒` badges, stats bar (`R: {replies} / I: {images}`), bold subject line, and multi-line wrapped comment preview with end ellipsis.
  - Left-click opens thread; middle-click opens thread in background tab.

### 5.3 Thread View (`ThreadView`, ID `"thread_scrollable"`)
- **Toolbar:**
  - Left: `← /{board}/` back button, `"Thread #{no}"` title, `"{N} posts"` pill, `"{M} images"` pill, red `"404"` badge (if `is_dead`), green `"▼ +{unread} new"` button (if `unread_count > 0`, clicking jumps to first unread post).
  - Right: 3 View Mode Toggle Buttons (`All Posts`, `📷 Images`, `🖼 Gallery`), Filter input, Refresh button, Auto-Update Toggle Button (`⏱ Auto (30s): ON` / `OFF` / disabled `⏱ Auto: OFF (Dead)`).
- **View Modes:**
  1. **All Posts (`ThreadViewMode::All`):** Linear vertical post stream (`12px` spacing).
  2. **Images Only (`ThreadViewMode::ImagesOnly`, key `i`):** Filters stream to posts with attachments (`has_file()`). Toggling ON selects the next visible image post; toggling OFF keeps the currently selected post anchored in view.
  3. **Gallery Grid (`ThreadViewMode::Gallery`, key `v`):** Wrapping grid of `GalleryCard`s (`220px` wide) displaying thumbnail, media type badge (`▶ WEBM`, `▶ MP4`, `▶ GIF`), dimensions & formatted filesize, post number, cache badge (`💾 Local` vs `🖼 Thumb`), `↗ Open` external viewer button, and `💬 Post` jump button.
- **Post Card Layout (`PostCard`):**
  - Alternating background (`bg_card` for even index, `bg_card_alt` for odd index; `accent` 1.5px border when focused; `match_highlight` border when matched by search/filter).
  - **Configurable Horizontal Width Mode (`PostCardWidthMode` & `post_card_max_width`):** Post cards across Thread, Merged Container, Board Index (OP + preview replies), Archive, and Inline Nested Replies size horizontally according to `settings.post_card_width_mode`:
    - `Tight` (default): Each card shrinks horizontally (`Length::Fixed(tight_w)`) to hug its exact measured content width (`compute_natural_post_card_width` via `cosmic_text` `measure_exact_text_size`, header width, file info bar, media box, and widest inline nested reply + indent), capped at `post_card_max_width` (`0px` default = hug content up to the available stream width with no artificial cap; or `>= 240px` with no upper limit).
    - `Fixed`: Each card renders at the exact pixel width `post_card_max_width` (clamped to the available viewport stream width; when `post_card_max_width == 0`, behaves like `Expand`).
    - `Expand`: Each card stretches across `100%` of the available stream width (`Length::Fill`).
  - **Header Row:** Post number `#123456` (`accent` if focused), `OP` badge, `DELETED` badge (if `deleted == Some(1)`), Author Name, Tripcode (`accent_green`), Poster ID badge, Country Flag (`16x11` local GIF with regional indicator emoji fallback and country name tooltip), Formatted UTC timestamp.
  - **File Info Bar:** `📁 filename.ext (1920x1080, 1.42 MB)` with clickable filename.
  - **Media & Comment Layout:**
    - Unexpanded thumbnail sits on the left (`max 125x125` for replies, `250x250` for OP) with subject & comment text on the right.
    - **Proportional Media Expansion:** Expanding an image (`ExpandedImage`) fits exact natural dimensions (`post.w` x `post.h`, falling back to decoded texture dimensions in Archive View) into `(max_card_inner_w, max_expanded_height)` without upscaling or vertical letterboxing.
    - **Minimum Text Width Pushdown (`MIN_SIDE_BY_SIDE_TEXT_WIDTH`):** Across Thread, Merged Container, Inline Nested Replies, Board Index (OP + preview replies), Local Archive, and offscreen `PostScreenshot`s, an inline-expanded non-video image pushes the right-column text (subject, reply backlinks, comment, and Archive metadata footer) **underneath** the image **if and only if** `max_card_inner_w - expanded_media_w - col_gap < min_text_width`, where `min_text_width = 300px * post_font_scale.max(1.0)` (raised to at least the Archive metadata row's natural width on Archive cards). Otherwise, text stays **side-by-side** to the right of the expanded image (and in `Tight` mode, the card shrinks horizontally around `expanded_media_w + col_gap + right_col_w`).
    - **Media Right-Click:** Right-clicking any thumbnail or expanded image opens the media in the system's default external viewer.
  - **Rich Comment, Selectable Text & Quote Backlinks (`rich_comment.rs`):**
    - **Selectable Comment Text:** Post comments across Thread, Merged Container, Board Index, Catalog, Archive, and Inline Nested Replies are rendered via a borderless, read-only selectable text widget (`SelectCommentEditor` wrapping `text_editor::Content` stored in `TabSession.comment_contents: HashMap<Vec<u64>, Content>`).
      - Supports click-drag character selection, double-click word selection, triple-click line selection, and `Ctrl+C` / `Cmd+C` copy while rejecting all mutating `Action::Edit` operations.
      - Uses a custom syntax highlighter (`ChanHighlighter`) to color greentext lines (`accent_green`), quote links `>>123456` / `>>>/board/123456` (`accent`), and HTTP/HTTPS URLs (`accent`).
      - **Vim Keybinding & Scroll Pass-Through:** Does not capture unmodified keyboard events or mouse wheel scroll events, ensuring single-key Vim navigation (`j`, `k`, `y`, `p`, `c`, `o`, etc.) and smooth scrolling work uninterrupted even after selecting text.
      - **Hit-Tested Quote & URL Clicks:** Single left-click or right-click on a `>>123456` quote token or URL resolves the exact `(line, column)` cursor coordinates via `quote_target_at_line_col`:
        - **Left-clicking** any `>>123456` quote (in comment text or Replies bar) toggles **inline recursive post nesting** directly beneath the post (`nested_replies.rs`, alternating `bg_input` and `bg_input_alt`), and left-clicking a URL opens it in the browser. Collapsing inline nested replies (via left-click, the `✕` unnest button, `c`, or `C`) checks the parent post or nested reply card bounds after layout (`pending_collapse_check_path` -> `CollapseBoundsResolved`) and realigns the viewport if the parent card ended up above the visible area.
        - **Right-clicking** any `>>123456` quote or nested post number records the current post in the Jump List and scrolls directly to the target post.
    - **Replies Bar & Stream Index Cache (`StreamIndexData`):** `TabSession::stream_index()` precomputes and caches `replies_map: HashMap<u64, Vec<u64>>`, `clean_comments: HashMap<u64, String>`, `local_quotes_by_post: HashMap<u64, Vec<u64>>`, and `post_index_by_no: HashMap<u64, usize>` keyed by `(total_posts, first_no, last_no)` so `view()` never parses HTML or scans for quote links on every frame.
    - **2-Slice Viewport Virtualization (`VirtualStreamPlan`):** For large streams (`> 80` visible posts and `!for_screenshot`), `PostStreamView` mounts `PostCard` widget trees only for the 16-post quantized union of the scrolled viewport slice and the focused post slice (`scroll_range ∪ focus_range`, typically 32–96 cards), substituting top, middle, and bottom `Space` heights (`estimate_post_card_height`) for offscreen ranges so `find_bounds` (`j`/`k`/`g`/`G`/`n`/`N`/`]`) always resolves the focused card while keeping widget tree construction and layout O(1). Offscreen PNG screenshots (`for_screenshot == true`) bypass virtualization for 100% pixel fidelity.

### 5.4 Merged Container View (`ContainerMergedView`, ID `"container_scrollable"`)
- **Toolbar:** Title `"📁 {container_title}"`, `"{T} threads"`, `"{P} posts"`, `"{I} images"` pills, View Mode toggles (`All Posts`, `📷 Images`, `🖼 Gallery`), Filter input, Refresh button.
- **Behavior:**
  - Collects all posts from all descendant `TabKind::Thread` tabs of the container and sorts them chronologically by `(post.time, post.no)`.
  - Switching to a Container tab immediately projects any child `thread_data` already loaded in `tab_states` (or cached on disk in `ArchiveStore`), and fetches any remaining child threads concurrently (`join_all` + `spawn_blocking`).
  - Each post card displays a clickable source thread badge (`/{board}/{thread_no} — {title}`) in the header that switches focus to that specific child thread tab when clicked.
  - Supports full media expansion, Gallery mode, O(1) reply backlink maps, and infinite recursive reply nesting across merged posts.
  - Automatically invalidates and rebuilds when child threads are added, removed, or reordered (`merged_container_thread_ids`).
  - Scrolling updates read state for each originating child thread and decrements unread badges on both the child tabs and the container folder.

### 5.5 Local Archive Explorer (`ArchiveView`, ID `"archive_scrollable"`)
- **Toolbar:** Title `"💾 Local Archive"` (or `"/{board}/ - Local Archive"`), `"{N} Threads"` pill, Board Picker Dropdown (`All Boards` or specific board), `💾 Full Media` filter toggle (`is_fully_archived`), Filter input, `🔄 Rescan Archive` button, `↺ Rebuild DB` button.
- **Body:** Stream of archived thread cards loaded from `archive.db` showing OP metadata, `✓ FULL MEDIA` badge (if all thread media is saved locally), collapsible OP comment (`CollapsibleComment` capped at `op_comment_max_height * post_font_scale` with overflow hidden and `▼ Show Full Post` / `▲ Collapse Post` toggle button or `c`/`C` keyboard shortcuts), inline media preview expansion, `Open Cached Thread →` button, and `🗑 Delete` button (removes thread folder from disk and record from SQLite).

---

## 6. Overlays & Modals

### 6.1 Bottom In-Page Search Bar (`SearchBar`, key `/`)
- Floating bottom bar with regex query input (`BOTTOM_SEARCH_INPUT_ID`), match counter (`"{current}/{total}"` or `"No matches"` in `danger`), `▲` Prev (`N`), `▼` Next (`n`), `Highlight` toggle, and `✕` Close (`Escape`).

### 6.2 Settings Window & Modal (`SettingsModal`, `src/gui/components/settings_modal.rs`, key `Ctrl+,` / `,`)
Encapsulated in `SettingsModalState` (`src/model/settings.rs`) and `Message::Settings(SettingsMessage)`. In GUI daemon mode, opening Settings spawns or focuses a dedicated resizable native OS window (`"rschan — Settings"`, default `860×640`, `min_size: 540×420`, persisted dimensions in `AppSettings`), with responsive fallback in headless/in-window views. Adapts its layout to viewport dimensions: left `155px` vertical category navigation rail on wide viewports (`>= 680px`) or compact wrapping horizontal top tab bar on narrow viewports (`< 680px`), plus a scrollable section-card detail pane and persistent bottom status/action footer. Keyboard shortcuts `Ctrl+Tab`/`Ctrl+PageDown` and `Ctrl+Shift+Tab`/`Ctrl+PageUp` or `Alt+1`..`Alt+6` switch tabs; `Tab`/`Shift+Tab` cycles input focus; `Escape` closes Settings:
1. **`⚙ General`:** Organized into three section cards: **Browsing & Appearance** (`Post Font Scale` `0.6x`–`2.5x`, `Post Card Width Mode` (`Tight (Hug Content)` / `Fixed Width` / `Expand (Full Width)`), `Post Card Max / Fixed Width` `0` default for unlimited/expand or `>= 240px` with no upper limit, `OP Post Max Height` `60..=2000px` or `0` for unlimited), **Thread Updates & Archiving** (`Auto-Archive` toggle, `Auto-Update` toggle, `Auto-Update Interval` `10..=3600s`), and **Screenshots** (`Save PNG to Disk` toggle, `Copy to Clipboard` toggle, `Storage Location Mode` (`Hard Path` vs `Relative to Data`), and the `Screenshots Directory` 3-tier path card when `Hard Path` is active).
2. **`🔐 Auth & Posting`:** Organized into three section cards: **Posting Defaults & User-Agent** (auto-saving `Default Name`, `Deletion Password`, and `HTTP User-Agent`), **Email Verification & Cookie Jar (`cookies.json`)** (wrapping status pills for `4chan_pass` Email Verification, `pass_id` 4chan Pass, and `Captcha Ticket`, inline raw `Cookie:` / Firefox DevTools Request Headers JSON input + `📥 Import Cookies` submit button, and wrapping `🌐 Open sys.4chan.org/signin` + `🗑 Clear Cookies` actions), and **4chan Pass Login** (`Token` + `PIN` authentication against `https://sys.4chan.org/auth`).
3. **`💾 Storage`:** Dedicated 3-tier section cards for **Local Archives & Database (`archive.db`)**, **Configuration File (`settings.json`)**, and **Tab Session State (`tab_tree_session.json`)**, pairing the path input with `💾 Save Path` on the first row, a full-width wrapped `Active: ...` path readout on the second row, and wrapping `📂 Open Folder` / `↺ Default` buttons on the third row so long paths never squish action buttons.
4. **`🎨 Theme`:** **Active Theme Preset** selector (`Dark`, `Light`, `Custom`) with preset color initializers, plus 4 semantic token cards (**Backgrounds (7)**, **Borders (2)**, **Text (3)**, **Accents & Status (7)**) rendered in a responsive 2-column (or 1-column on narrow widths) grid of color swatches and hex inputs.
5. **`⌨ Keybinds`:** Live **Filter & Manage Keybindings** search bar + `↺ Reset All to Default`, followed by 6 domain section cards (**Tab Tree & Sidebar**, **Post & Thread Navigation**, **View Modes, Media & Appearance**, **Posting, `(You)` & Deletion**, **Screenshots**, **Search, Archive & Application**) with per-row modified highlight and `↺` single-action reset (`ResetSingleActionKeybind`).
6. **`🔍 Filters`:** Wrapping header bar with category dropdown displaying active rule counts per field (`FilterCategoryOption`), `↺ Clear Category` button (`ClearFilterCategory`), and total active rules badge, above a height-filling multiline 4chan X rule `text_editor`.

### 6.3 Floating & Detachable Quick Reply / New Thread Composer (`QuickReplyPanel`, `src/gui/components/quick_reply.rs`, keys `q` / `Q` / `a`)
- **In-Window Floating Mode:** Anchored at bottom-right by default; draggable anywhere inside the main window via its `⠿` header bar, resizable via its bottom-right `◢` handle, and collapsible (`—` / `▢`) into a compact header bar.
- **Detached Native OS Window Mode (`iced::daemon`):** Clicking `↗ Detach` (or pressing `Alt+d`) or dragging the floating panel past the outer edge of the main window spawns a standalone native OS window (`detached_window_id`) that can be moved freely across monitors and resized natively. Includes `📌 Pin` (`Alt+i`, locks composer to a specific tab across tab switches), `⬆ Top` (`AlwaysOnTop`), and `↙ Dock` (`Alt+d`, returns composer to the main window without losing draft state).
- **Form Controls:** `Name`, `Options` + `[Sage]` toggle (`Alt+s`), `Subject` (always shown on New Thread, toggleable `[Subj]` on Reply), multiline `Comment` with `>>post_no` quote insertion and Edit/Preview toggle (`Ctrl+p`), file attachment (`📁` browse, drag-and-drop `FileDropped`, `📋 Img` / `Ctrl+v` clipboard paste, `[Spoiler]` (`Alt+p`), `[Randomize Filename]` (`Alt+f`)), CAPTCHA challenge loader (`Ctrl+r`) and focus toggle (`Ctrl+k`), and `Ctrl+Enter` / `Ctrl+s` submission.
- **`(You)` Tracking & Inline Post Deletion (`mode=usrdel`):**
  - Submitted posts are automatically recorded in `archive.db` (`user_posts` table) and can be toggled manually on any post via `Y` or clicking the `(You)` header badge.
  - `(You)` posts display a green `(You)` pill and `accent_green` border; replies quoting a `(You)` post display an orange `↩ (You)` badge, `accent_orange` border, `>>123456 (You)` inline quote labels, and highlighted `(You)` unread counters in the Thread Toolbar and Sidebar Tab Tree.
  - Pressing `D` / `Delete` or clicking `🗑` in a post header opens an inline deletion confirmation bar (`Delete #post_no?`, focused deletion password input, `🗑 Delete Post` (`Enter`), `🖼 File Only` (`Alt+Enter`), and `Cancel` (`Escape`)). Remotely deleted posts are preserved locally with `deleted = Some(1)` (or `filedeleted = Some(1)`). In `ArchiveView`, pressing `D` / `Delete` deletes the focused archived thread.

---

## 7. `iced` (`0.15-dev` `master`) Widget, Layout & Offscreen Rendering Conventions

When building or modifying GUI views (`src/gui/`) or headless offscreen rendering (`src/gui/screenshot.rs`, `tests/common/mod.rs`) against the pinned `iced` `0.15-dev` revision:

- **Type-Erased `Element` Conversion (`.boxed()`, NOT `.into()`):** Widgets in `iced 0.15-dev` do **not** implement `Into<Element>`. Import `use iced::Widget;` and call `.boxed()` to convert any widget (`Container`, `Column`, `Row`, `Button`, `Text`, `Space`) into `Element<'a, Message>`. Likewise, `Column::new()` and `Row::new()` are generic over their child widget type `W` by default; when pushing heterogeneous widgets in a loop or conditional, call `.push(child.boxed())`.
- **`text_input` Value Ownership:** `text_input(placeholder, value)` takes `value` via `IntoFragment<'a>` rather than `&str`. When constructing `text_input` inside a loop over borrowed locals, pass an owned `String` (`val.clone()`) so the returned `Element<'a, _>` does not borrow a stack-local variable.
- **Palette Resolution:** Access the active `AppPalette` via `app.active_palette` on `ChanApp` or `settings.resolve_palette()` on `AppSettings` (`bg_base`, `bg_surface`, `bg_card`, etc.).
- **Widget Trait & Layout Pass:** `Element` implements `iced::advanced::Widget` directly (`use iced::advanced::{Layout, Widget};`):
  ```rust
  let mut tree = iced::advanced::widget::Tree::empty();
  tree.diff(&mut root);
  root.layout(&mut tree, &renderer, &limits);
  let layout_size = tree.size;
  root.draw(
      &tree,
      &mut renderer,
      &iced::Theme::Dark,
      &iced::advanced::renderer::Style { text_color: palette.text_primary },
      Layout::new(layout_size),
      iced::mouse::Cursor::Unavailable,
      &viewport,
  );
  ```
- **Headless CPU (`tiny-skia`) Screenshot Renderer:** Construct the offscreen renderer via `<iced::Renderer as iced::advanced::renderer::Headless>::new(settings, Some("tiny-skia"))`, pre-decode referenced `image::Handle::Path` assets into `Handle::Rgba` (`hydrate_media_cache_for_posts`) so `tiny-skia` draws them synchronously in a single frame, and capture RGBA bytes with `renderer.screenshot(size, scale_factor, background_color)`.
