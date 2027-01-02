# 02 — Windows, Tabs, Tree Structure, History & Privacy

## 1. Multi-Window Workspace (`WindowWorkspace`)

Scry manages one or more top-level OS windows inside a single `WindowWorkspace`:

- Each window has a unique runtime `WindowId`, dimensions (`width`, `height`, defaults `1280 × 840`, minimums `480 × 360`), `sidebar_visible` (default `true`), `is_private_window` (default `false`), and its own independent `TabTree`.
- Exactly one window is tracked as `focused_window_index`.
- **Undo Stacks (workspace-global, capped at 100 entries each):**
  - `closed_tabs`: LIFO stack of `ClosedTabEntry` (`{ subtree: TabSubtree }`). Reopening (`Ctrl+Shift+t`) restores the entire closed subtree at its original `old_parent_id` and `old_sibling_index` (or at the root if `old_parent_id` no longer exists).
  - `closed_windows`: LIFO stack of `ClosedWindowEntry` (`{ window: WindowTreeSnapshot }`). Reopening (`Ctrl+Shift+n`) recreates the window with its full `TabTree`.
  - **Privacy invariant:** Closing a `PrivateTab` or a private window **MUST NEVER** push an entry onto `closed_tabs` or `closed_windows`.

---

## 2. Tree Style Tabs (`TabTree`)

Each window owns a forest of `TabNode`s ordered by `root_tabs: uint64[]` and per-node `children: uint64[]`.

### `TabNode` Data Model
| Field | Type | Invariants |
|---|---|---|
| `id` | `uint64` | Strictly monotonic unique ID within the session (`>= 1`). |
| `parent_id` | `uint64 \| null` | `null` iff `id` is in `root_tabs`. Acyclic invariant enforced on every reparenting operation. |
| `children` | `uint64[]` | Ordered list of direct child IDs. Every child's `parent_id == this.id`. |
| `title` | `string` | Display label in sidebar & window title. Editable via `F2` (`rename_active_tab`). |
| `kind` | `ShellTabKind` | One of: `"Blank"`, `"Container"`, or `{"View": PluginRoute}`. |
| `is_collapsed` | `boolean` | When `true`, descendants are hidden in the sidebar tree (does not affect `children` list). |
| `badge` | `TabBadge` | `{ primary_count?, highlight_count?, highlight_label?, alert_label? }` (e.g., unread count, `(You)` reply count, `"404"` dead alert). |
| `is_private` | `boolean` | `true` for `PrivateTab`s. |
| `watched` | `boolean` | `true` for explicitly watched tabs (`WatchedTab`, default `false`). Persisted across sessions on non-private tabs; toggled via `toggle_watch_tab` (`Ctrl+Alt+b`) or the sidebar tab context menu (`Watch Tab` / `Unwatch Tab`). |
| `route_history` | `RouteHistory` | Per-tab Back/Forward stack (max 64 entries per direction). |
| `container_view_mode` | `ContainerViewMode` | `"Auto" \| "PluginMerged" \| "UnifiedFeed" \| "FolderOverview"` (meaningful when `kind == "Container"` or when viewing a parent tab with children). |

### Tree Operations & Invariants
1. **Visible Traversal Order:** Depth-first pre-order over `root_tabs`, skipping descendants of any node with `is_collapsed == true`. `select_next_tab` / `select_prev_tab` wrap around this visible order.
2. **Sibling & Hierarchy Navigation:**
   - `switch_parent_tab`: Focus `active.parent_id` if present.
   - `switch_child_tab`: Expand `active` if collapsed, then focus `active.children[0]` if present.
   - `switch_prev_sibling_tab` / `switch_next_sibling_tab`: Move to adjacent sibling in the same parent's `children` (or `root_tabs`).
3. **Structural Edits:**
   - `move_tab_up` / `move_tab_down`: Swap with previous/next sibling (preserving entire subtree). When a `TabSelection` is active, moves all maximal selected roots together in visible order without scrambling relative order at edges.
   - `increase_indent`: Reparent `active` as the last child of its immediately preceding sibling. When a `TabSelection` is active, reparents all maximal selected roots (contiguous or non-contiguous) as direct children of the immediately preceding sibling above the topmost selected root, preserving visible order; no-op when the topmost selected root has no preceding sibling.
   - `decrease_indent`: Reparent `active` as the immediate next sibling of its current `parent_id`. When a `TabSelection` is active, promotes all maximal selected roots by one level while preserving sibling order.
   - `promote_child_tabs` (**Promote All Children**, `Ctrl+Alt+[`, also in the tab context menu): Outdents every direct child `[C1..Cn]` of the target tab `T` by one level so they become immediate next siblings of `T` under `T`'s parent in their original order, preserving all grandchildren under each `Ci` and keeping `T` itself in place (works on `Container` folders and on multi-selection in bottom-to-top order).
   - **Drag-and-drop:** Supports dropping a tab (or all maximal selected roots when dragging a selected tab, showing an `"N tabs"` badge) *before*, *after*, or *inside* (as child of) another tab, or at the root end, within the same window or across windows. Dropping onto any dragged node or any descendant of a dragged node **MUST** be rejected.
4. **Multi-Tab Selection (`TabSelection`):**
   - Each window's `TabTree` maintains an ephemeral, RAM-only `selected_tabs` set and `selection_anchor` (never persisted to `tab_tree_session.json`).
   - **Mouse selection:**
     - `Ctrl/Cmd+Click` toggles the clicked tab in `selected_tabs` (seeding `{active_tab, clicked_tab}` when starting from an empty selection) and updates `selection_anchor`.
     - `Shift+Click` selects the inclusive visible range between `selection_anchor` (falling back to `active_tab`) and the clicked tab, skipping collapsed descendants, while keeping `selection_anchor` anchored.
     - Plain click activates the tab and clears `TabSelection`; pressing on an already-selected tab preserves `TabSelection` so dragging moves the whole batch, clearing only on release without drag.
     - Right-clicking a selected tab when `selected_tabs.len() >= 2` opens a batch context menu (Move Up/Down, Indent, Outdent, Promote All Children, Move N Tabs to New Window, Close N Selected Tabs, Clear Selection); right-clicking an unselected tab clears `TabSelection` and opens the single-tab menu.
   - **Keyboard selection:**
     - `toggle_tab_selection` (`Ctrl+Alt+Shift+Space`): Toggles `active_tab` in `selected_tabs` and updates `selection_anchor`.
     - `select_next_tab_extend` (`Ctrl+Alt+Shift+j`, `Ctrl+Shift+PageDown`) / `select_prev_tab_extend` (`Ctrl+Alt+Shift+k`, `Ctrl+Shift+PageUp`): Steps `active_tab` across visible rows and extends `selected_tabs` inclusively from `selection_anchor`.
     - `select_next_tab` (`Ctrl+Tab`, `Ctrl+PageDown`, `Ctrl+Alt+j`) / `select_prev_tab` (`Ctrl+Shift+Tab`, `Ctrl+PageUp`, `Ctrl+Alt+k`) preserve `TabSelection` so keyboard users can step through tabs and toggle non-contiguous items.
     - `select_all_tabs` and `clear_tab_selection` are unbound by default; `Escape` (`close_overlay`) clears `TabSelection` after modals/rename/search and before dockable panels or `StreamSelection`.
   - **Batch deduplication & sidebar chrome:**
     - All batch operations (arrange, drag/drop, close, tear-off, and `collapse_active_tab` / `expand_active_tab`) deduplicate `selected_tabs` to **maximal selected roots** (dropping any selected tab whose ancestor is also selected) in visible DFS pre-order.
     - Selected rows render an accent tint + border; when `selected_tab_count > 0`, the sidebar header displays a clickable `"N selected"` clear pill.
5. **Closing & Subtree Promotion:**
   - `close_active_tab`: Closes the active tab (or all maximal selected roots when a `TabSelection` is active) and its descendants (or promotes children if configured; default closes subtree as a unit and records `ClosedTabEntry` undo snapshots for non-private subtrees).
   - `close_child_tabs`: Closes all direct and indirect descendants of the active tab while keeping the active tab open.
   - **Dead-Tab Promotion (`close_subtree_dead_tabs` / `close_window_dead_tabs`):**
     - A tab is "dead" when its `badge.alert_label` indicates a 404/archived-dead terminal state (e.g., 4chan 404 thread).
     - Closing dead tabs **MUST** promote any living children of a closed dead tab up to the dead tab's parent so living sub-threads are never accidentally lost.
6. **Move to New Window (`move_tab_to_new_window`):**
   - Detaches `active` (or all maximal selected roots when a `TabSelection` is active) and their entire subtrees from the current window and inserts them as roots of a newly created window. If all moved roots are `PrivateTab`s (or the single moved root is private), the new window inherits `is_private_window = true`; per-tab privacy is always preserved.

---

## 3. Per-Tab Navigation History (`RouteHistory`)

Each `TabNode` maintains `back_stack` and `forward_stack` of `RouteHistoryEntry { title, kind, scroll_y_px? }`, each capped at **64** entries:

- **Navigate to new route:** Push the current `{ title, kind, scroll_y_px }` onto `back_stack` (evicting oldest if `len == 64`) and clear `forward_stack`.
- **Navigate Back (`Alt+[`):** Pop from `back_stack`, push current (with its current `scroll_y_px`) onto `forward_stack`, restore popped `{ title, kind, scroll_y_px }`.
- **Navigate Forward (`Alt+]`):** Pop from `forward_stack`, push current (with its current `scroll_y_px`) onto `back_stack`, restore popped `{ title, kind, scroll_y_px }`.
- Navigating to the exact same canonical `uri` is a no-op (does not duplicate history entries).

---

## 4. Privacy Model (`PrivateTab` Contagion & Purge)

Private browsing is enforced at the domain and runtime layers with strict contagion and zero-leak guarantees:

### Contagion Rules
1. Any tab opened inside a window with `is_private_window == true` **MUST** have `is_private = true`.
2. Any child tab opened from a parent tab with `is_private == true` **MUST** inherit `is_private = true` (even inside a normal window).
3. Any tab explicitly opened via `new_private_tab` (`Ctrl+Alt+t`), `stream_open_private` (`Ctrl+Alt+o`), or `stream_open_private_background` (`Alt+Shift+o`) has `is_private = true`.
4. Private status is sticky for the lifetime of the tab (cannot be downgraded to non-private).

### Zero-Leakage Invariants
While `is_private == true`, the shell and all plugins **MUST NOT**:
- Persist the tab or its window into `tab_tree_session.json`.
- Push the tab onto `closed_tabs` / `closed_windows`.
- Record visits in `visit_history.json`.
- Write fetched posts, threads, feeds, notes, or media into SQLite stores or `RollingCache`.
- Auto-save screenshots to disk (screenshots from a `PrivateTab` go to clipboard only unless the user explicitly invokes Save As).
- Send account-class cookies unless `use_account_cookies_in_private_tabs == true` (access-class cookies such as Cloudflare clearance MAY be shared; see `06-networking-cookies-and-rate-limiting.md`).

### Total Purge (`AllPrivateClosed`)
The instant the count of open `PrivateTab`s across all windows transitions from `> 0` to `0`, the runtime **MUST** synchronously trigger `AllPrivateClosed`:
1. Clear `SharedCookieStore` private RAM overlay and private User-Agent overrides.
2. Increment `MediaStore` private cache epoch and evict all private media keys.
3. Increment `private_screenshot_epoch` (cancelling any in-flight private screenshot jobs) and clear the OS clipboard if the last clipboard write originated from a `PrivateTab`.
4. Delete any ephemeral `0700` temp files created for private external media playback.
5. Notify every plugin (`on_all_private_closed()`) to wipe in-memory private state (e.g., private notes, private scratchpad drafts).

---

## 5. Bookmarks & Visit History

### Bookmarks (`<data_dir>/bookmarks.json`)
- Schema: `{ "bookmarks": Bookmark[] }` where each `Bookmark` contains:
  - `uri`: `string` (canonical unique key)
  - `title`: `string`
  - `plugin_id`: `string`
  - `tags`: `string[]` (optional)
  - `created_at_unix`: `uint64`
- `toggle_bookmark` (`Ctrl+Shift+d`) adds or removes the active tab's canonical `uri` (disabled for `"Blank"` and `"Container"` tabs without a URI).

### Visit History (`<data_dir>/visit_history.json`)
- Schema: `{ "entries": VisitHistoryEntry[] }` where each entry contains:
  - `uri`: `string` (unique key)
  - `title`: `string`
  - `plugin_id`: `string`
  - `visit_count`: `uint64`
  - `last_visited_unix`: `uint64`
- Updated on non-private tab navigation only. Deduplicated by `uri`, incrementing `visit_count` and updating `last_visited_unix`.

---

## 6. Quick Switcher (`Ctrl+Shift+k`)

A modal fuzzy-search palette over four live sources, ranked by match score and recency:
1. **Open Tabs** across non-private windows (shows window index, tree breadcrumb, plugin icon, title, URI). Normal-window `QuickSwitcher` **MUST** exclude all `PrivateTab`s (including `PrivateTab`s inside the current normal window) and all tabs in `PrivateWindow`s (matching `OpenTabsSearch` privacy isolation); a `PrivateWindow`'s `QuickSwitcher` searches only tabs within that `PrivateWindow`.
2. **Bookmarks** from `bookmarks.json`.
3. **Visit History** from `visit_history.json`.
4. **Archived Threads/Feeds** from plugin archive indices (optional/async).

### Key Handling
- Typing filters results instantaneously (case-insensitive substring / subsequence scoring).
- `ArrowDown` / `Ctrl+n` / `Tab`: Next result.
- `ArrowUp` / `Ctrl+p` / `Shift+Tab`: Previous result.
- `PageDown` / `PageUp`: Page results down / up.
- `Enter`: Focus existing open tab (switching windows if necessary) or open selected bookmark/history/archive item in a new tab.
- `Escape`: Close palette without changing focus.

---

## 6b. Open-Tabs Full-Text Search (`Ctrl+Alt+f`)

A dedicated modal full-text search overlay (`OpenTabsSearch`) over the bodies, titles, and authors of posts/comments inside open tabs:
- **Matcher:** Reuses the shared text matcher supporting case-insensitive substring queries and `/regex/flags` syntax.
- **Loaded + Cold Local-Cache Fallback:** Searches in-memory loaded posts/comments across open tabs immediately, and for cold/unhydrated non-private tabs falls back to local plugin stores with zero network traffic.
- **Scope & Privacy Isolation:**
  - Normal windows default to searching tabs in the current window, with an `"All Windows"` toggle to search across all non-private windows. Normal windows **MUST** exclude all `PrivateTab`s and all tabs in `PrivateWindow`s.
  - `PrivateWindow`s search only tabs within that `PrivateWindow` (and hide/disable `"All Windows"`), and never query disk-backed local stores for private tabs.
- **Activation & Navigation:**
  - `ArrowDown` / `Ctrl+n`, `ArrowUp` / `Ctrl+p`, `PageDown` / `PageUp`: Move selection and scroll the highlighted row into view.
  - `Enter`: Focuses the target window and tab, focuses the matched item inside the tab, and aligns it in the stream viewport.
  - `Escape`: Closes the overlay without changing focus.

---

## 7. Unread Jump & Desktop Notifications

- **Next Unread Tab (`Ctrl+Alt+u`):** Cycles through open tabs in visible tree order that have `badge.highlight_count > 0` (prioritized first) or `badge.primary_count > 0`.
- **`TabJumpList` & Last Active Tab (`Ctrl+Shift+o` / `Ctrl+Shift+i` / `Ctrl+6`):**
  - Each `AppWindowState` maintains a bounded, ephemeral, RAM-only **`TabJumpList`** (max `64` entries, strictly per-window and never persisted to disk) plus an independent `last_active_tab` pointer.
  - Every active-tab change within the window (clicks, foreground opens, `QuickSwitcher`, `NextUnreadTab`, `Ctrl+Tab`/`Ctrl+Shift+Tab`, `Alt+h/l/j/k`, `Ctrl+6`, `Ctrl+Shift+t`, and close fallbacks) records at the cursor tip (truncating any forward tail and suppressing consecutive duplicates, while preserving non-consecutive revisits); background opens (`Alt+o`) do not record.
  - `tab_jump_back` (`Ctrl+Shift+o`) and `tab_jump_forward` (`Ctrl+Shift+i`) step the cursor by `[N]` (`CountPrefix`, default `1`, clamped) without recording new entries; `switch_last_active_tab` (`Ctrl+6`) always ping-pongs to `last_active_tab` and records the switch.
  - Closing or moving tabs out of a window prunes removed tab IDs from `TabJumpList` (collapsing resulting adjacent duplicates) and clears `last_active_tab` if removed. Jumping to a tab inside a collapsed parent branch auto-expands its collapsed ancestors and reveals it in the sidebar.
- **Desktop Notifications (`desktop_notifications` setting) & `WatchedTab`:**
  - `"off"`: Master mute — never emit OS desktop notifications, even for watched tabs.
  - `"highlights_and_watched"` *(legacy alias `"highlights_only"` accepted on load)*: Emit when `highlight_count` increases on any non-private tab **and** whenever `primary_count` increases on a tab that is effectively watched (`tab.watched == true` or any ancestor `Container` node has `watched == true`).
  - `"all_unread"`: Emit whenever `primary_count` or `highlight_count` increases on any non-private tab.
  - **Combined 1-per-refresh delivery:** Each tab refresh emits at most one combined OS notification for that tab (e.g., `"+5 new items (1 (You))"`, `"+5 new items"`, or `"+2 new (You) activities"`), never one per individual post. Watching a `Container` folder propagates watched status to its non-private descendant tabs so each updated child tab notifies individually with its own title; `Container` rollup updates never double-fire a second notification.
  - **Active-tab & OS focus suppression:** Notifications **MUST** be suppressed whenever the updated tab is already the active tab of the currently OS-focused application window; notifications still fire for background tabs and whenever the application window is unfocused.
  - **Sidebar indicator & strictly notification-only semantics:** Watched tabs display a subtle bell indicator in the sidebar tab row. Marking a tab as watched never forces background network polling when auto-refresh is disabled.
  - **Platform delivery & notification image:** Native OS notifications are dispatched via `notify-send` on Linux (`-i <path>`), `osascript` on macOS, and hidden Windows PowerShell WinRT toast notifications on Windows (`appLogoOverride` image). When a non-private tab provides a locally cached post thumbnail (e.g., latest unread `(You)` reply, latest unread post, or OP thumbnail), that image is attached to the notification; otherwise, notifications fall back to a locally cached default application icon. Settings also provides a **Test Notification** action to verify host OS delivery.
  - **Privacy invariant:** `PrivateTab`s and `PrivateWindow`s **MUST** never emit OS desktop notifications (even if marked watched), so private titles or activity never appear in OS notification history.

---

## 8. System Tray & Background Residency (`SystemTray` / `TrayBehavior`)

Scry optionally registers a persistent host OS notification-area icon (`SystemTray`) keyed off `ShellProfile.app_id` (so standalone `scry-chan` and `scry-x` coexist alongside `scry` without collisions) displaying the embedded theme-matched Tetraskele icon:

- **Tray Interactions & Context Menu:**
  - Primary activation (left-click) toggles window visibility (`Hide` ↔ `Show`).
  - Context menu provides **Show** / **Hide**, **Open Settings** (restoring the window if hidden before opening Settings), and **Quit** (explicit clean exit).
  - Tooltip displays `<app_name>` when no non-private unread activity exists, or `<app_name> — N unread` (and `(M highlights)` when highlights exist) across non-private tabs only.
- **Close-to-Tray (`close_to_tray`):**
  - Closing a secondary browser window while another browser window remains open closes only that secondary window normally.
  - Closing the **last remaining browser window** when `close_to_tray == true` and a host tray icon is active hides the browser window—along with any open detached `SettingsWindow` or detached `DockablePanel` windows—instead of exiting. Background polling, `WatchedTab` desktop notifications, and single-instance local IPC remain active.
  - If `close_to_tray == false` or no host tray service is available, closing the last browser window exits cleanly.
- **Minimize-to-Tray (`minimize_to_tray`):**
  - When `minimize_to_tray == true` and a host tray icon is active, minimizing the last remaining browser window un-minimizes and hides the window (and auxiliary windows) to the tray on platforms that report client minimize events (X11, Windows, macOS). Wayland compositors that do not expose client minimize events rely on Close-to-Tray and `--start-minimized`.
- **Focus Clearing for `WatchedTab` Alerts:**
  - Hiding to the tray **MUST** clear OS window focus state so even the tab that was active prior to hiding emits desktop notifications while hidden.
- **Privacy & Explicit Quit Invariants:**
  - Open `PrivateTab`s and `PrivateWindow`s remain alive in RAM while hidden in the tray, **MUST NEVER** leak titles, unread counts, or highlight counts into the tray tooltip or context menu, and **MUST** be purged (`AllPrivateClosed`) on explicit **Quit** (`quit_application`, default `Ctrl+Shift+q`, tray menu **Quit**, or `QuickSwitcher` **Quit**).
  - `QuickSwitcher` also provides **Hide to System Tray** and **Quit** commands.
- **Single-Instance IPC Restore:**
  - Launching `scry` again or sending an `ExternalOpen` / `open_urls` IPC request (unless `--background` or `--start-minimized`) while hidden in the tray **MUST** automatically restore and focus the window (along with any hidden auxiliary windows).
