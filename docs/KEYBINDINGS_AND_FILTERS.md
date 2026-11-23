# Keybindings & 4chan X Filter Engine Specification

This document specifies the two-layer shell + plugin keyboard command registry, multi-key chord sequence rules (`KeybindSequence`), navigation state machines, and the 4chan X-compatible post filtering engine in `bough` and `rschan`.

---

## 1. Two-Layer Keybinding Engine (`bough-core`, `bough-runtime` & `bough-plugin-chan::model::command`)

### Two-Layer Dispatch (`ShellCommand` vs Scoped Plugin `KeybindSequence` + `SettingsWindow` Shortcuts)
1. **Standalone `SettingsWindow` Layer (when `SettingsWindow` has OS focus):** While the standalone `SettingsWindow` is focused (`window_id == settings_window_id`), keyboard events are isolated from background browser windows: `Ctrl+Tab` / `Ctrl+PageDown` and `Ctrl+Shift+Tab` / `Ctrl+PageUp` cycle next/previous sections; `Escape` cancels any active reset confirmation (`PendingSettingsReset`: `AllSettings`, `PluginSettings`, or `AllKeybindings`) first, else unfocuses an active text input, else closes `SettingsWindow`; `Ctrl+w` (or `Cmd+w`) closes `SettingsWindow` immediately. Inline `SettingsTab`s inside browser windows also cancel an active `PendingSettingsReset` on `Escape` before standard browser tab shortcuts.
2. **Global Shell Layer (`ShellCommand` in `ShellSettings::shell_keybinds`, compiled onto `CompiledSequenceMap<ShellCommand>`):** Evaluated across all browser windows and tabs by `SettingsController` (`Ctrl+t` `NewTab`, `Ctrl+w` `CloseActiveTab`, `Ctrl+,` `OpenSettings` opening/focusing the standalone `SettingsWindow`, `Escape` `CloseOverlay` dismissing active shell overlays, open `DockablePanel`s, or plugin overlays via `PluginInputEvent::CloseOverlay { is_input_focused }`, `Alt+[`/`Alt+]` `NavigateBack`/`NavigateForward`, `Alt+Left`/`Alt+Right` `DecreaseIndent`/`IncreaseIndent`, etc.). Both `ShellCommand` and plugin keybindings share the single `CompiledSequenceMap<A>` engine (`CompiledKeybinds::from_overrides(defaults, user_overrides)` + `KeybindSequence::conflicts_with`).
3. **Built-in `UnifiedFeed` & Plugin-Scoped Layers (`default_stream_keybind_specs()`, `PluginCore::keybind_specs` / `AppCommand`):** `SettingsController` compiles Built-in Stream shortcuts (`ShellSettings::stream_keybinds` over `default_stream_keybind_specs()`, evaluated strictly when the active tab is a `Container` in `ContainerViewMode::UnifiedFeed`), while `RuntimeRouter` / `ViewRouter` owns the single canonical `CompiledPluginKeybinds` per `PluginCore` (`ChanCore` holds zero shadow keybind tables, evaluated only when the active tab belongs to that plugin). `PluginInputEvent::RawKeyPress` is dispatched strictly to the active tab's `PluginCore` plus any `PluginCore` owning a currently open `DockablePanel` (`Alt+*` chords pass through `FocusKeyboardCapturer` even when a text input is focused). Navigation and focus commands in `PluginCore` emit toolkit-free `ScrollIntent`s (`SnapTop`, `SnapBottom`, `ScrollBy`, `ScrollToY`, `AlignItem`), `FocusCycleIntent`s (`Tab`/`Shift+Tab`), and `FocusTarget`s, which `bough-iced` executes via two-phase `scroll_ops` and widget focus operations. Supports **multi-key chord sequences** (`KeybindSequence`, e.g. `"g g"` and `"a"` `new_note` in `NotesPlugin`; pressing `Escape` cancels an in-progress prefix) and groups actions under optional `PluginKeybindSpec::category` headers in Settings while always exposing true factory defaults in `default_sequences` with **zero** out-of-the-box collisions against `ShellCommand`.
4. **Collision Visibility, Search & Bulk Resets:** The `Keybindings` settings section filters by action title, description, category, or bound chord; highlights modified rows (`p.accent`) with conditional per-row `Reset` buttons; provides per-card `Reset Section` (`ResetAllShellKeybinds` / `ResetAllStreamKeybinds` / `ResetAllPluginKeybinds`) and top-level `Reset All Keybindings` (with inline confirmation); and displays warning badges whenever a stream or plugin sequence's leading chord collides with a global `ShellCommand` (`find_shell_keybind_collisions`).

### Chord & Sequence Format (`KeybindChord` & `KeybindSequence`)
- Stored in `shell.json` (`shell_keybinds` + `stream_keybinds` + `plugin_keybinds`) and per-plugin `<config_dir>/plugins/<id>.json` (`keybinds: HashMap<String, Vec<String>>`).
- Space-separated chords form a multi-key sequence (e.g., `"g g"` -> `[KeybindChord("g"), KeybindChord("g")]`); single chords work identically (e.g., `"navigate_next": ["j", "Down"]`).
- **Live Draft Validation (`parse_shell_chord_csv` & `parse_plugin_sequence_csv`):** Editing a binding in Settings retains raw draft text (`keybind_drafts`) while typing so commas, spaces, and partial modifiers (`"Ctrl+"`, `"Ctrl+t, "`, `"g "`) are never swallowed mid-edit; empty `""` unbinds the action cleanly (`[]`), and malformed chord/sequence drafts highlight the input border in `p.danger` while keeping the last valid binding active.
- **Modifier Parsing:** Case-insensitive `Ctrl`, `Shift`, `Alt` prefixes separated by `+` (including `"Ctrl++"` for `Ctrl` + `+`).
- **Single-Character Uppercase:** A single uppercase ASCII letter `"G"` or `"J"` automatically implies `shift = true` and normalizes `key = "g"` or `"j"`.
- **Key Aliases:**
  - `esc` / `escape` -> `"escape"`
  - `up` / `arrowup` -> `"arrowup"`, `down` / `arrowdown` -> `"arrowdown"`
  - `left` / `arrowleft` -> `"arrowleft"`, `right` / `arrowright` -> `"arrowright"`
  - `pgup` / `pageup` -> `"pageup"`, `pgdn` / `pagedown` -> `"pagedown"`
  - `return` / `enter` -> `"enter"`, `slash` -> `"/"`
- **Input Focus Guard:**
  - When a text input or text editor has focus (`is_input_focused == true`), single-character Vim keys and unmodified navigation keys are **ignored** so the user can type normally.
  - `Escape` (`CloseOverlay`) **always** triggers even when an input is focused.
- **Conflict Resolution:**
  - Updating an action's keybindings in Settings removes any conflicting sequences within the same scope so each sequence maps deterministically to a single action.

---

## 2. Complete Registry of `AppCommand` Actions

### Post & Grid Navigation
| Action Key (`settings.json`) | Enum Variant | Default Chords | Behavior |
| :--- | :--- | :--- | :--- |
| `navigate_next` | `NavigateNext` | `["j"]` | Selects next visible (non-filtered) post/card and scrolls into view (`Animation::Instant`) |
| `navigate_prev` | `NavigatePrev` | `["k"]` | Selects previous visible post/card and scrolls into view (scrolls to `0.0` when on first post) |
| `navigate_top` | `NavigateTop` | `["g"]` | Selects first visible post/card and snaps viewport to top (`0.0`) |
| `navigate_bottom` | `NavigateBottom` | `["G", "Shift+g"]` | Selects last visible post/card and snaps viewport to bottom |
| `navigate_next_nested` | `NavigateNextNested` | `["J", "Shift+j", "Shift+Down"]` | Steps forward through inline nested replies (Thread/Container) or preview replies (Board Index) (`stream.sub_focus`) |
| `navigate_prev_nested` | `NavigatePrevNested` | `["K", "Shift+k", "Shift+Up"]` | Steps backward through inline nested replies (Thread/Container) or preview replies (Board Index) (`stream.sub_focus`) |
| `jump_backward` | `JumpBackward` | `["Ctrl+o"]` (+ Mouse Back) | Pops previous post/scroll position from the per-tab Jump List (max 100 entries) |
| `jump_forward` | `JumpForward` | `["Ctrl+i"]` (+ Mouse Forward) | Moves forward in the per-tab Jump List |
| `navigate_next_you_reply` | `NavigateNextYouReply` | `["]"]` | Jumps to the next `(You)` post or reply quoting `(You)` |
| `navigate_prev_you_reply` | `NavigatePrevYouReply` | `["["]` | Jumps to the previous `(You)` post or reply quoting `(You)` |

### Viewport Scrolling
| Action Key (`settings.json`) | Enum Variant | Default Chords | Behavior |
| :--- | :--- | :--- | :--- |
| `scroll_selected_to_top` | `ScrollSelectedToTop` | `["t"]` | Aligns top edge of currently focused post card, thread card, or nested/preview reply with top of viewport across Thread, Container, Board Index, Catalog, and Archive views |
| `scroll_selected_to_bottom` | `ScrollSelectedToBottom` | `["b"]` | Aligns bottom edge of currently focused post card (including expanded nested replies), thread card (including preview replies), or nested/preview reply with bottom of viewport across Thread, Container, Board Index, Catalog, and Archive views |
| `scroll_view_up` | `ScrollViewUp` | `["ArrowUp"]` | Scrolls active view up by `80px` and clamps `PostFocus` (`focused_idx`) to the bottommost substantially visible card if the focused card scrolls off the bottom edge |
| `scroll_view_down` | `ScrollViewDown` | `["ArrowDown"]` | Scrolls active view down by `80px` and clamps `PostFocus` (`focused_idx`) to the topmost substantially visible card if the focused card scrolls off the top edge |
| `scroll_view_page_up` | `ScrollViewPageUp` | `["Ctrl+u", "PageUp"]` | Scrolls active view up by `0.8 * viewport_height` and clamps `PostFocus` (`focused_idx`) to the bottommost substantially visible card when the focused card leaves the viewport |
| `scroll_view_page_down` | `ScrollViewPageDown` | `["Ctrl+d", "PageDown"]` | Scrolls active view down by `0.8 * viewport_height` and clamps `PostFocus` (`focused_idx`) to the topmost substantially visible card when the focused card leaves the viewport |

> **Viewport-Clamped `PostFocus` Invariant:** Across Thread, Merged Container, Board Index, and Archive Explorer views, `ScrollViewUp`, `ScrollViewDown`, `ScrollViewPageUp`, `ScrollViewPageDown`, and mouse wheel / scrollbar scrolling (`Scrolled(viewport)`) keep `TabSession::stream.focused_idx` inside the active viewport (`[scroll_y, scroll_y + viewport_height]`). While the currently focused card (including tall posts spanning the viewport) remains substantially visible, `focused_idx` is unchanged; once scrolling pushes the focused card out of view, `focused_idx` clamps in-place (without card-edge snapping) to the **topmost** substantially visible card when scrolling down or the **bottommost** substantially visible card when scrolling up, clearing `stream.sub_focus` and hydrating surrounding comments.

### Opening, Media Expansion & Nesting
| Action Key (`settings.json`) | Enum Variant | Default Chords | Behavior |
| :--- | :--- | :--- | :--- |
| `open_selected` | `OpenSelected` | `["o", "Enter"]` | Opens selected thread (Board/Catalog/Archive); in Thread/Container, downloads & expands image inline (or launches video externally) |
| `open_thread_background` | `OpenThreadBackground` | `["Alt+o"]` | Opens selected thread in a background child/sibling tab (or blinks existing tab if already open) |
| `toggle_inline_expand` | `ToggleInlineExpand` | `["e"]` | Toggles inline image/GIF expansion on focused post (or focused nested reply); skips videos |
| `toggle_media_zoom` | `ToggleMediaZoom` | `["z"]` | Toggles `Fit ↔ 1:1` (`FullResolution`) media zoom on the focused inline-expanded image in Thread, Merged Container, Inline Nested Replies, and Archive Explorer views (no-op on Board Index) |
| `toggle_all_inline_expand` | `ToggleAllInlineExpand` | `["E", "Shift+e"]` | Expands all images in thread/container if any are unexpanded; otherwise collapses all |
| `open_image_external` | `OpenImageExternal` | `["O", "Shift+o"]` | Downloads original media (if needed) and opens in OS default viewer (`xdg-open`/`open`/`start`); if focused on a nested reply, jumps to that reply's root post |
| `open_file_explorer` | `OpenFileExplorer` | `["Ctrl+e"]` | Opens the active thread/board local archive folder in the system file manager |
| `toggle_post_nesting` | `TogglePostNesting` | `["c"]` | In Thread/Container: nests/collapses all direct replies and outgoing same-thread & cross-thread quotes under the selected root post; in Board Index/Archive: expands/collapses the focused OP post's truncated comment |
| `toggle_sub_nesting` | `ToggleSubNesting` | `["C", "Shift+c"]` | In Thread/Container: nests/collapses replies and outgoing same-thread & cross-thread quotes on the focused inline nested reply (`stream.sub_focus`); in Board Index/Archive: expands/collapses all overflowing OP post comments in the view |
| `close_focused_nested_post` | `CloseFocusedNestedPost` | `["d"]` | Closes (unnests) the single currently focused inline nested post (`stream.sub_focus`) and any deeper descendants underneath it, advancing `sub_focus` to its next sibling, previous sibling, parent nested post, or root post |
| `toggle_video_playback` | `ToggleVideoPlayback` | `["Space"]` | Launches/toggles video playback for selected video post |
| `toggle_video_mute` | `ToggleVideoMute` | `["m"]` | Toggles video audio mute state |
| `copy_post_text` | `CopyPostText` | `["y"]` | Copies the focused post's (or focused nested reply's) cleaned comment text to the system clipboard |
| `copy_post_media` | `CopyPostMedia` | `["p"]` | Copies the focused post's (or focused nested reply's) original media to the system clipboard (downloading original media first if not yet cached locally) |
| `quote_selected_post` | `QuoteSelectedPost` | `["q"]` | Opens/focuses the active tab's Quick Reply composer and quotes the focused post: auto-selects `Reply { board, thread_no }` if the composer was closed or content-empty, or keeps `PostDestination` locked when non-empty (inserting `>>post_no` on the same board or `>>>/board/post_no` cross-board) |
| `toggle_quick_reply` | `ToggleQuickReply` | `["Q", "Shift+q", "a"]` | Opens or closes the active tab's tab-scoped Quick Reply / New Thread composer (`DockablePanelId::for_tab`) |
| `toggle_post_preview` | `TogglePostPreview` | `["Ctrl+p"]` | Toggles between Edit and Preview modes in the Quick Reply composer |
| `load_captcha` | `LoadCaptcha` | `["Ctrl+r"]` | Loads or reloads the CAPTCHA challenge for the active Quick Reply `PostDestination` |
| `toggle_captcha_focus` | `ToggleCaptchaFocus` | `["Ctrl+k"]` | Toggles keyboard focus between the comment editor and CAPTCHA challenge |
| `submit_post` | `SubmitPost` | `["Ctrl+Enter", "Ctrl+s"]` | Submits the active tab's Quick Reply or New Thread draft (fires even when a text input is focused; respects `📌 Keep Open` via `Alt+i`, plus composer toggles `Alt+s` Sage, `Alt+p` Spoiler, `Alt+f` Randomize Filename, `Alt+d` Detach/Dock) |
| `delete_selected_post` | `DeleteSelectedPost` | `["D", "Shift+d", "Delete"]` | Opens the inline post/file deletion confirmation bar (`mode=usrdel`) on the focused `(You)` post, or deletes the focused archived thread in Archive View |
| `toggle_post_you` | `TogglePostYou` | `["Y", "Shift+y"]` | Toggles `(You)` ownership tracking on the focused post and persists it in `archive.db` (`user_posts` table) |
| `toggle_post_selection` | `TogglePostSelection` | `["Alt+s"]` (plus `s` in Thread/Container) | Marks or unmarks the currently focused root post in `TabSession::selected_posts` for multi-post screenshot capture |
| `screenshot_selected_posts` | `ScreenshotSelectedPosts` | `["S", "Shift+s"]` | Renders a PNG screenshot of `TabSession::selected_posts` (if non-empty) or the currently focused root post card (including inline-expanded media and nested replies) |
| `screenshot_thread` | `ScreenshotThread` | `["Ctrl+Shift+s"]` | Renders a full-height PNG screenshot of all visible posts in the active `Thread` or `Container` view (respecting active view mode and filters) |

### View Modes, Refresh & Pagination
| Action Key (`settings.json`) | Enum Variant | Default Chords | Behavior |
| :--- | :--- | :--- | :--- |
| `toggle_images_only` | `ToggleImagesOnly` | `["i"]` | Toggles between `All Posts` and `Images Only` view modes |
| `toggle_gallery` | `ToggleGallery` | `["v"]` | Toggles `Gallery` grid mode in Thread and Container views |
| `toggle_catalog` | `ToggleCatalog` | `["V", "Shift+v"]` | Switches between Board Index and Catalog (`Board <-> Catalog`) or returns from a Thread to its Board Index |
| `cycle_catalog_sort` | `CycleCatalogSort` | `["s"]` | Cycles Catalog sort order: `BumpOrder -> Date -> Replies -> Images -> BumpOrder` |
| `refresh_view` | `RefreshView` | `["r"]` | Refreshes active Board, Catalog, Thread, Container, or Archive view and resets the thread's auto-update timer |
| `refresh_all_threads` | `RefreshAllThreads` | `["R", "Shift+r"]` | Refreshes all non-dead open Thread tabs in the background and resets each thread's auto-update timer |
| `toggle_auto_update` | `ToggleAutoUpdate` | `["u"]` | Toggles periodic background auto-updating (`auto_update_interval_secs`, default `30s`) for the active Thread tab |
| `next_page` | `NextPage` | `["L", "Shift+l"]` | Advances to next board index page |
| `prev_page` | `PrevPage` | `["H", "Shift+h"]` | Returns to previous board index page |

### Reusable `VirtualStream` & `UnifiedFeed` Keybind Pack (`bough_core::default_stream_keybind_specs()`)
Plugins using `VirtualStreamController` (e.g. `BookmarksPlugin` via `VirtualStreamController::handle_stream_keybind`) and Bough's built-in `ContainerViewMode::UnifiedFeed` (customizable via `ShellSettings::stream_keybinds` under `"Unified Feed"` in `bough://settings/keybindings`, and scoped strictly to active `UnifiedFeed` container tabs so plugin tabs are never intercepted) share the 6-action `default_stream_keybind_specs()` pack with zero `ShellCommand` collisions:
- `stream_next` (`["j", "ArrowDown"]`) — Next Item
- `stream_prev` (`["k", "ArrowUp"]`) — Previous Item
- `stream_top` (`["g g", "Home"]`) — Jump to Top
- `stream_bottom` (`["G", "End"]`) — Jump to Bottom
- `stream_activate` (`["Enter", "o"]`) — Open Focused Item (`VirtualStreamOutcome::Activated(usize)`)
- `stream_zoom_media` (`["z"]`) — Toggle Full-Resolution Media Zoom (`Fit ↔ 1:1`)

### Tab Tree, Multi-Window & Hierarchy Management (`bough_core::ShellCommand`)
> Note: Tab tree, multi-window, `RouteHistory` Back/Forward, in-page search, sidebar, and Settings shortcuts live exclusively on `bough_core::ShellCommand` (`ShellSettings::shell_keybinds`) and are never duplicated in `AppCommand`.

| Action Key (`shell.json`) | `ShellCommand` Variant | Default Chords | Behavior |
| :--- | :--- | :--- | :--- |
| `navigate_back` | `NavigateBack` | `["Alt+["]` | Steps backward one entry in the active tab's per-tab `RouteHistory` (`back_stack`) |
| `navigate_forward` | `NavigateForward` | `["Alt+]"]` | Steps forward one entry in the active tab's per-tab `RouteHistory` (`forward_stack`) |
| `select_next_tab` | `SelectNextTab` | `["Ctrl+Tab", "Ctrl+PageDown"]` | Switches to next visible tab in flattened tree order (wraps around) |
| `select_prev_tab` | `SelectPrevTab` | `["Ctrl+Shift+Tab", "Ctrl+PageUp"]` | Switches to previous visible tab in flattened tree order (wraps around) |
| `new_tab` | `NewTab` | `["Ctrl+t"]` | Creates a new blank tab and focuses the URL input (navigating on a childless blank tab replaces it in-place) |
| `new_private_tab` | `NewPrivateTab` | `["Ctrl+Alt+t"]` | Creates a new blank Private Tab (`🕶️`, `is_private = true`) and focuses the URL input |
| `new_window` | `NewWindow` | `["Ctrl+n"]` | Opens a new application window with a fresh blank tab and focuses its URL input |
| `new_private_window` | `NewPrivateWindow` | `["Ctrl+Alt+n"]` | Opens a new Private Window (`rschan [Private]`, `is_private_window = true`) with a fresh blank Private Tab and focuses its URL input |
| `move_tab_to_new_window` | `MoveTabToNewWindow` | `["Ctrl+Shift+w", "Alt+w"]` | Detaches the active tab and its descendant subtree into a newly opened application window (creates a Private Window if the subtree is private; no-op if already the sole root tab) |
| `reopen_closed_tab` | `ReopenClosedTab` | `["Ctrl+Shift+t"]` | Reopens the most recently closed tab subtree (from `private_closed_tabs` in private context, else `closed_tabs`) into the currently focused window (up to 100 entries) |
| `reopen_closed_window` | `ReopenClosedWindow` | `["Ctrl+Shift+n"]` | Reopens the most recently closed application window (from `private_closed_windows` in private context, else `closed_windows`) and its tab tree (up to 100 entries) |
| `clear_closed_history` | `ClearClosedHistory` | `[]` | Clears all closed tab and closed window history entries for the active context (private or regular) |
| `new_container` | `NewContainer` | `["Alt+t", "Ctrl+Shift+g"]` | Creates a new Container folder tab and opens inline rename with `"Container"` selected |
| `close_active_tab` | `CloseActiveTab` | `["Ctrl+w", "x"]` | Closes the active tab (and its subtree), recording it in closed-tab history; auto-closes the window if it becomes empty while other app windows remain open |
| `close_child_tabs` | `CloseChildTabs` | `["X", "Shift+x", "Ctrl+Alt+w"]` | Closes all child/descendant tabs under the active tab while keeping the active tab itself open (recording closed child subtrees in closed-tab history) |
| `close_subtree_dead_tabs` | `CloseSubtreeDeadTabs` | `["Alt+x"]` | Closes all 404'd (`badge.alert_label == "404"`) tabs in the active tab's subtree (including the active tab if 404'd), promoting any live child tabs up one level |
| `close_window_dead_tabs` | `CloseWindowDeadTabs` | `[]` | Closes all 404'd (`badge.alert_label == "404"`) tabs across the focused window, promoting any live child tabs up one level |
| `toggle_sidebar` | `ToggleSidebar` | `["Ctrl+b"]` | Shows/hides the left Tree Style Tab sidebar |
| `rename_active_tab` | `RenameActiveTab` | `["F2"]` | Starts inline renaming of the active tab with its existing title focused and selected |
| `collapse_active_tab` | `CollapseActiveTab` | `["h", "ArrowLeft", "Left"]` | Collapses active tab's children (or selects parent if already collapsed/leaf) |
| `expand_active_tab` | `ExpandActiveTab` | `["l", "ArrowRight", "Right"]` | Expands active tab's children |
| `increase_indent` | `IncreaseIndent` | `["Alt+L", "Alt+Shift+l", "Ctrl+]", "Ctrl+Right", "Alt+Right"]` | Indents active tab to become a child of its preceding sibling |
| `decrease_indent` | `DecreaseIndent` | `["Alt+H", "Alt+Shift+h", "Ctrl+[", "Ctrl+Left", "Alt+Left"]` | Outdents active tab to become the next sibling of its parent |
| `move_tab_up` | `MoveTabUp` | `["Alt+K", "Alt+Shift+k", "Ctrl+Shift+Up", "Alt+Up"]` | Swaps active tab with its preceding sibling |
| `move_tab_down` | `MoveTabDown` | `["Alt+J", "Alt+Shift+j", "Ctrl+Shift+Down", "Alt+Down"]` | Swaps active tab with its next sibling |
| `switch_parent_tab` | `SwitchParentTab` | `["Alt+p", "Alt+h", "Ctrl+1"]` | Selects the parent tab of the active tab |
| `switch_child_tab` | `SwitchChildTab` | `["Alt+c", "Alt+l", "Ctrl+4"]` | Selects the first child tab of the active tab (uncollapsing if needed) |
| `switch_prev_sibling_tab` | `SwitchPrevSiblingTab` | `["Alt+k", "Ctrl+2"]` | Selects previous sibling tab under the same parent (loops around) |
| `switch_next_sibling_tab` | `SwitchNextSiblingTab` | `["Alt+j", "Ctrl+3"]` | Selects next sibling tab under the same parent (loops around) |

### Search, Overlays, Archive & Typography (`ShellCommand` & `AppCommand`)
| Action Key | Enum Variant | Default Chords | Behavior |
| :--- | :--- | :--- | :--- |
| `open_search` | `ShellCommand::OpenSearch` | `["/", "Ctrl+Shift+f"]` | Governed exclusively by `ShellSettings::shell_keybinds` (no hardcoded `Ctrl+f` override): opens bottom in-page regex search bar in the focused window, focuses its input, and selects all current query text (`Ctrl+Shift+f` also works while another text input is focused) |
| `find_next` | `ShellCommand::FindNext` | `["n"]` | Jumps to next search match in active view |
| `find_prev` | `ShellCommand::FindPrev` | `["N", "Shift+n"]` | Jumps to previous search match in active view |
| `focus_filter_input` | `AppCommand::FocusFilterInput` | `["f", "Ctrl+f"]` | Focuses the active tab's top toolbar `Filter` text input and selects all current filter text |
| `focus_url_input` | `ShellCommand::FocusUrlInput` | `["Ctrl+l"]` | Unhides sidebar (if hidden) in the focused window, focuses the top URL input, and selects all current URL text |
| `open_settings` | `ShellCommand::OpenSettings` | `["Ctrl+,"]` | Opens or focuses the standalone singleton `SettingsWindow` without modifying open browser tabs |
| `open_archive` | `OpenArchive` | `["Ctrl+Shift+a"]` | Opens Local Archive Explorer tab |
| `archive_cycle_board` | `ArchiveCycleBoard` | `["B", "Shift+b"]` | In Board Index, Thread, and Container views: aligns the bottom edge of just the focused post body (excluding preview replies or child nested replies) with the bottom of the viewport; in Archive View: toggles/cycles the board filter dropdown |
| `archive_rescan` | `ArchiveRescan` | `["Alt+r"]` | Triggers incremental archive directory rescan in Archive View |
| `archive_toggle_full_media` | `ArchiveToggleFullMedia` | `["F", "Shift+f"]` | Toggles `Full Media Only` filter in Archive View |
| `increase_ui_scale` | `ShellCommand::IncreaseUiScale` | `["Ctrl+=", "Ctrl++"]` | Increases application-wide `ShellSettings::ui_scale` by `0.1x` (up to `2.5x`, active across browser windows, `SettingsWindow`, detached panels, and focused text inputs) |
| `decrease_ui_scale` | `ShellCommand::DecreaseUiScale` | `["Ctrl+-", "Ctrl+_"]` | Decreases application-wide `ShellSettings::ui_scale` by `0.1x` (down to `0.5x`, active across browser windows, `SettingsWindow`, detached panels, and focused text inputs) |
| `reset_ui_scale` | `ShellCommand::ResetUiScale` | `["Ctrl+0"]` | Resets application-wide `ShellSettings::ui_scale` to `1.0x` |
| `close_overlay` | `CloseOverlay` (`ShellCommand::CloseOverlay`) | `["Escape"]` | Owned by `BrowserShell` (delegates `PluginInputEvent::CloseOverlay` to `PluginCore::on_input` when active): closes Settings confirmation/window, sidebar board picker/rename/context menu, Quick Reply, delete confirmation bar, search bar, or expanded media |

---

## 3. 4chan X Post Filter Engine (`model::filter` & Declarative `chan:filters` `SettingsSectionSpec`)

### Filter Categories (`FilterField`)
Rules are grouped by category in `settings.post_filters` (a map from category key to newline-separated rule text, edited in `ChanSettingsState<String>` via `SettingsControlSpec::SegmentedChoices` + `SettingsControlSpec::TextArea` in `chan:filters`):
1. `general`: Matches across `Subject`, `Name`, `Filename`, and `Comment`.
2. `comment`: Clean comment text (`post.clean_com()`).
3. `subject`: Clean subject line (`post.clean_sub()`).
4. `name`: Poster name (`post.clean_name()`).
5. `tripcode`: Poster tripcode (`post.trip`).
6. `uniqueid`: Poster ID (`post.id`, exact string match by default).
7. `postid`: Post number (`post.no.to_string()`, exact string match by default).
8. `pass`: 4chan Pass year (`post.since4pass`).
9. `capcode`: Moderator/Admin capcode (`post.capcode`).
10. `flag`: Country code or country name (`post.country` / `post.country_name`).
11. `filename`: Original attachment filename stem (`post.filename`).
12. `dimensions`: Image/video dimensions formatted as `"{w}x{h}"` (e.g. `"1920x1080"`).
13. `filesize`: Attachment size in bytes (`post.fsize`).
14. `md5`: Base64 MD5 hash (`post.md5`, exact string match by default).

### 4chan X Rule Syntax (`parse_filter_line`)
Each non-empty line not starting with `#` is parsed as:
```
/pattern/flags; [option1:val1; option2:val2; ...]
```
or, for exact string fields (`uniqueid`, `postid`, `md5`) when not enclosed in `/.../`:
```
exact_value; [option1:val1; ...]
```

### Supported Rule Options
- `boards:g,v,pol;` — Only apply rule on the specified comma-separated boards.
- `exclude:b,trash;` — Do not apply rule on the specified boards.
- `op:only;` — Only match Original Posts (`post.is_op()`).
- `op:no;` — Only match replies (`!post.is_op()`).
- `file:only;` — Only match posts with an attachment (`post.has_file()`).
- `file:no;` — Only match text-only posts (`!post.has_file()`).
- `type:subject,comment;` — Override target `FilterField`s for this rule.
- `highlight` or `highlight:class;` — Do not hide the post (`hide = false`); instead highlight the post card border using `match_highlight`.
- `top:yes;` — Compatibility option parsed cleanly alongside `highlight`.

### Runtime Filtering Behavior
- **Hiding:** If any compiled `FilterRule` with `hide == true` matches a post on the active board, `is_post_visible` returns `false` (or `is_thread_visible` hides the thread if its OP matches).
- **Navigation Skipping:** All keyboard navigation commands (`j`, `k`, `g`, `G`, `o`, `e`) operate exclusively over visible indices (`visible_post_indices`), automatically skipping hidden posts.
- **Initial Selection on Load/Refresh:** When a Board Index or Thread loads or refreshes, `focused_idx` is automatically set to the **first visible** post/thread index rather than `0` if index `0` is hidden by a filter.
