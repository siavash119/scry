# Keybindings & Post Filter Engines Specification

This document specifies the two-layer shell + plugin keyboard command registry, multi-key chord sequence rules (`KeybindSequence`), navigation state machines, the 4chan X-compatible post filter engine (`ChanPlugin`), and the local `XFilterRule` engine (`XPlugin`) in `bough` and `rschan`.

---

## 1. Two-Layer Keybinding Engine (`bough-core`, `bough-runtime` & Plugins)

### Dispatch Priority
1. **Standalone `SettingsWindow` Layer (when `SettingsWindow` has OS focus):** Isolated from background browser windows: `Ctrl+Tab` / `Ctrl+PageDown` and `Ctrl+Shift+Tab` / `Ctrl+PageUp` cycle sections; `Escape` cancels any active reset confirmation (`PendingSettingsReset`) first, else unfocuses an active text input, else closes `SettingsWindow`; `Ctrl+w` closes `SettingsWindow`.
2. **Global Shell Layer (`ShellCommand` in `ShellSettings::shell_keybinds`, compiled onto `CompiledSequenceMap<ShellCommand>`):** Evaluated across all browser windows (`Ctrl+t` `NewTab`, `Ctrl+w` `CloseActiveTab`, `Ctrl+,` `OpenSettings`, `Escape` `CloseOverlay`, `Alt+[`/`Alt+]` `NavigateBack`/`NavigateForward`, etc.).
3. **Open `DockablePanel` & Active-Tab Plugin Layers (`CompiledPluginKeybinds` & `default_stream_keybind_specs()`):**
   - `ShellCore` prioritizes `CompiledPluginKeybinds` for any `PluginCore` owning an open `DockablePanel` in the focused window (`allow_while_input_focused: true` chords such as `Ctrl+Enter`, `Ctrl+s`, `Alt+m`, `Alt+v`, `Alt+a` fire even when the composer editor holds focus), followed by the active tab's `PluginCore` (or `ShellSettings::stream_keybinds` when viewing a `Container` in `ContainerViewMode::UnifiedFeed`).
   - Plugins declare all shortcuts exclusively through `PluginCore::keybind_specs()` (zero shadow keybind tables inside `on_input(RawKeyPress)`), supporting multi-key sequences (`"g g"`, canceled by `Escape`) with **zero** factory-default collisions against `ShellCommand`.

### Chord & Sequence Format (`KeybindChord` & `KeybindSequence`)
- Stored in `shell.json` (`shell_keybinds`, `stream_keybinds`, `plugin_keybinds`).
- Space-separated chords form a multi-key sequence (`"g g"`); comma-separated entries bind multiple alternatives (`"j, ArrowDown"`).
- Single uppercase ASCII letters (`"G"`, `"J"`, `"Q"`, `"R"`, `"D"`, `"H"`, `"L"`) or shifted punctuation (`"{"`, `"}"`) automatically normalize with `shift = true`.
- When a text input or editor has focus (`is_input_focused == true`), unmodified printable/navigation keys and standard clipboard/editing chords (`Ctrl+a/c/x/v/z/y`) are never intercepted (`is_editing_chord_blocked_in_input`).

---

## 2. Reusable `VirtualStream` & `UnifiedFeed` Keybind Pack (`bough_core::default_stream_keybind_specs()`)

Shared by `ContainerViewMode::UnifiedFeed` (`ShellSettings::stream_keybinds`) and stream-based plugins (`XPlugin`, `NotesPlugin`):
- `stream_next` (`["j", "ArrowDown"]`) — Next Item
- `stream_prev` (`["k", "ArrowUp"]`) — Previous Item
- `stream_top` (`["g g", "Home"]`) — Jump to Top
- `stream_bottom` (`["G", "End"]`) — Jump to Bottom
- `stream_activate` (`["Enter", "o"]`) — Open Focused Item
- `stream_zoom_media` (`["z"]`) — Toggle Full-Resolution Media Zoom (`Fit ↔ 1:1`)
- `stream_jump_back` (`["Ctrl+o"]`) — Jump Backward in `StreamJumpList` (restoring `(item_key, sub_focus, scroll_y)`)
- `stream_jump_forward` (`["Ctrl+i"]`) — Jump Forward in `StreamJumpList`

---

## 3. `ChanPlugin` Registry (`AppCommand` in `bough-plugin-chan::model::command`)

### Post, Attachment & Grid Navigation
| Action Key | Enum Variant | Default Chords | Behavior |
| :--- | :--- | :--- | :--- |
| `navigate_next` | `NavigateNext` | `["j"]` | Selects next visible post/card and scrolls into view |
| `navigate_prev` | `NavigatePrev` | `["k"]` | Selects previous visible post/card and scrolls into view |
| `navigate_top` | `NavigateTop` | `["g"]` | Selects first visible post/card and snaps to top |
| `navigate_bottom` | `NavigateBottom` | `["G", "Shift+g"]` | Selects last visible post/card and snaps to bottom |
| `navigate_next_nested` | `NavigateNextNested` | `["J", "Shift+j", "Shift+Down"]` | Steps forward through inline nested or preview replies (`stream.sub_focus`) |
| `navigate_prev_nested` | `NavigatePrevNested` | `["K", "Shift+k", "Shift+Up"]` | Steps backward through inline nested or preview replies (`stream.sub_focus`) |
| `navigate_next_attachment` | `NavigateNextAttachment` | `["}", "Shift+]", "Shift+Right"]` | Cycles focus to the next attachment on a multi-file post |
| `navigate_prev_attachment` | `NavigatePrevAttachment` | `["{", "Shift+[", "Shift+Left"]` | Cycles focus to the previous attachment on a multi-file post |
| `jump_to_new_posts` | `JumpToNewPosts` | `[]` | Jumps to the first unread post in the active thread |
| `jump_backward` | `JumpBackward` | `["Ctrl+o"]` (+ Mouse Back) | Pops previous post/scroll position from the per-tab Jump List |
| `jump_forward` | `JumpForward` | `["Ctrl+i"]` (+ Mouse Forward) | Moves forward in the per-tab Jump List |
| `navigate_next_you_reply` | `NavigateNextYouReply` | `["]"]` | Jumps to the next `(You)` post or reply quoting `(You)` |
| `navigate_prev_you_reply` | `NavigatePrevYouReply` | `["["]` | Jumps to the previous `(You)` post or reply quoting `(You)` |

### Viewport Scrolling, Media, Nesting, Posting & Screenshots
| Action Key | Enum Variant | Default Chords | Behavior |
| :--- | :--- | :--- | :--- |
| `scroll_selected_to_top` | `ScrollSelectedToTop` | `["t"]` | Aligns top edge of focused card/reply with top of viewport |
| `scroll_selected_to_bottom` | `ScrollSelectedToBottom` | `["b"]` | Aligns bottom edge of focused card/reply with bottom of viewport |
| `scroll_view_up` / `down` | `ScrollViewUp` / `Down` | `["ArrowUp"]` / `["ArrowDown"]` | Scrolls by `80px` and clamps `focused_idx` inside viewport |
| `scroll_view_page_up` / `down` | `ScrollViewPageUp` / `Down` | `["Ctrl+u", "PageUp"]` / `["Ctrl+d", "PageDown"]` | Scrolls by `0.8 * viewport_height` with viewport focus clamping |
| `open_selected` | `OpenSelected` | `["o", "Enter"]` | Opens selected thread (Board/Catalog/Archive) or expands focused media / plays video |
| `open_thread_background` | `OpenThreadBackground` | `["Alt+o"]` | Opens selected thread in a background child tab |
| `toggle_inline_expand` | `ToggleInlineExpand` | `["e"]` | Expands/collapses focused image/GIF attachment |
| `toggle_post_attachments_expand` | `TogglePostAttachmentsExpand` | `["Alt+e"]` | Expands or collapses all attachments on the focused multi-file post |
| `toggle_all_inline_expand` | `ToggleAllInlineExpand` | `["E", "Shift+e"]` | Expands or collapses all images across the thread/container |
| `toggle_media_zoom` | `ToggleMediaZoom` | `["z"]` | Toggles `Fit ↔ 1:1` (`FullResolution`) media zoom |
| `open_image_external` | `OpenImageExternal` | `["O", "Shift+o"]` | Opens original media in external viewer (or jumps to root post from nested reply) |
| `open_file_explorer` | `OpenFileExplorer` | `["Ctrl+e"]` | Opens local archive folder in OS file manager |
| `toggle_post_nesting` | `TogglePostNesting` | `["c"]` | Nests/collapses direct replies & outgoing quotes (or expands truncated OP comment) |
| `toggle_sub_nesting` | `ToggleSubNesting` | `["C", "Shift+c"]` | Nests/collapses focused sub-reply (or expands all OP comments on Board/Archive) |
| `close_focused_nested_post` | `CloseFocusedNestedPost` | `["d"]` | Unnests the focused inline nested reply |
| `toggle_video_playback` / `mute` | `ToggleVideoPlayback` / `Mute` | `["Space"]` / `["m"]` | Launches/toggles video playback / mute |
| `copy_post_text` / `media` | `CopyPostText` / `Media` | `["y"]` / `["p"]` | Copies cleaned comment text or original media to clipboard |
| `quote_selected_post` | `QuoteSelectedPost` | `["q"]` | Opens Quick Reply and quotes focused post |
| `toggle_quick_reply` | `ToggleQuickReply` | `["Q", "Shift+q", "a"]` | Opens/closes tab-scoped Quick Reply / New Thread composer |
| `toggle_post_preview` | `TogglePostPreview` | `["Ctrl+p"]` | Toggles Edit/Preview in Quick Reply |
| `load_captcha` / `toggle_captcha_focus` | `LoadCaptcha` / `ToggleCaptchaFocus` | `["Ctrl+r"]` / `["Ctrl+k"]` | Loads CAPTCHA / cycles editor ↔ CAPTCHA focus |
| `submit_post` | `SubmitPost` | `["Ctrl+Enter", "Ctrl+s"]` | Submits active Quick Reply / New Thread draft |
| `delete_selected_post` | `DeleteSelectedPost` | `["D", "Shift+d", "Delete"]` | Opens inline post/file deletion bar (`(You)`) or deletes archived thread |
| `toggle_post_you` | `TogglePostYou` | `["Y", "Shift+y"]` | Toggles `(You)` tracking in `archive.db` (`user_posts`) |
| `toggle_post_selection` | `TogglePostSelection` | `["Alt+s"]` | Marks/unmarks focused post for screenshot capture |
| `toggle_selected_only` | `ToggleSelectedOnly` | `["Alt+v"]` | Toggles `Selected Posts Only` stream filter mode |
| `screenshot_selected_posts` | `ScreenshotSelectedPosts` | `["S", "Shift+s"]` | Captures PNG screenshot of selected/focused post(s) |
| `screenshot_thread` | `ScreenshotThread` | `["Ctrl+Shift+s"]` | Captures full-height PNG screenshot of visible stream |
| `toggle_images_only` / `gallery` / `catalog` | `ToggleImagesOnly` / `Gallery` / `Catalog` | `["i"]` / `["v"]` / `["V"]` | Switches Thread/Board/Catalog view modes |
| `cycle_catalog_sort` | `CycleCatalogSort` | `["s"]` | Cycles `Bump -> Date -> Replies -> Images` |
| `refresh_view` / `refresh_all_threads` | `RefreshView` / `RefreshAllThreads` | `["r"]` / `["R"]` | Refreshes active view or all live open Thread tabs |
| `toggle_auto_update` | `ToggleAutoUpdate` | `["u"]` | Toggles periodic thread auto-updating |
| `next_page` / `prev_page` | `NextPage` / `PrevPage` | `["L"]` / `["H"]` | Steps Board Index pages |
| `focus_filter_input` | `FocusFilterInput` | `["f", "Ctrl+f"]` | Focuses top toolbar `Filter` input |
| `open_archive` / `archive_cycle_board` / `archive_rescan` / `archive_toggle_full_media` | Archive actions | `["Ctrl+Shift+a"]` / `["B"]` / `["Alt+r"]` / `["F"]` | Opens/controls Local Archive Explorer |

---

## 4. `XPlugin` Scoped Keybindings (`bough-plugin-x::core`)

Includes all 8 `default_stream_keybind_specs()` actions (`j`/`k`, `g g`/`G`, `Enter`/`o`, `z`, `Ctrl+o`/`Ctrl+i`) plus:

### X Stream & Media (`category: "X Stream & Media"`, blocked while input focused)
| Action ID | Default Sequence | Behavior |
| :--- | :--- | :--- |
| `media_tile_1` .. `media_tile_4` | `["1"]` .. `["4"]` | Focuses and expands/collapses media grid tile `1`–`4` on the focused `XCard` or focused inline nested post (or launches `.mp4`/GIF in configured external player) |
| `media_tile_prev` / `media_tile_next` | `["{"]` / `["}"]` | Cycles intra-card tile focus backward / forward across `1`–`4` media attachments |
| `toggle_inline_expand` | `["e"]` | Expands/collapses the focused media tile, collapsed filter stub, or `[Show more replies]` cursor |
| `toggle_post_nesting` | `["c"]` | Expands/collapses all direct reply backlinks (and parent target) inline beneath the focused root `XCard` (fetches missing thread replies on demand) |
| `toggle_sub_nesting` | `["C"]` | Expands/collapses sub-replies inline beneath the currently focused inline nested post (`XSubKey::NestedPost`, up to depth 8) |
| `navigate_next_nested` / `navigate_prev_nested` | `["J", "Shift+Down"]` / `["K", "Shift+Up"]` | Steps `sub_focus` DFS forward / backward through open inline nested cards (`J` falls back to activating `quoted_post` when no nested cards are open) |
| `close_focused_nested_post` | `["d"]` | Collapses the currently focused inline nested card (`XNestedPath`) and advances focus to the next sibling or parent |
| `activate_quoted_post` | `["Alt+q"]` | Jumps inline to the quoted post (recording `StreamJumpList` entry) if present in the stream, else opens a child `ConversationThread` tab |
| `open_external_player` | `["O"]` | In `DownloadArchiveThenPlay` mode (default), downloads & muxes the post's media via `yt-dlp` (with HTTP `.mp4` fallback), archives it into `XStore` (`orig/`, or `0700` `tmpfs` RAM in `PrivateTab`s), and opens the local file in the native media player; in `OpenLinkInPlayer` mode, opens the link directly in the native media player |
| `open_in_browser` | `["w"]` | Opens the focused post's canonical URL in the external web browser (`CrossUrlMode::ForceExternal`) |
| `toggle_hide_reposts` | `["H"]` | Toggles hiding pure reposts (`reposted_by.is_some()`) on the active tab |
| `toggle_media_only` | `["i"]` | Toggles filtering the active tab to posts with media attachments |
| `toggle_hide_before_op` | `["B"]` | Toggles hiding conversation replies written strictly before the OP (`hide_posts_before_op`, filtering injected platform ads) |
| `toggle_thread_mode` | `["t"]` | Toggles `ConversationThread` between unindented `Nested` (`ChanPlugin`-style) mode and `Flat` chronological mode |
| `load_more_focal` | `["m"]` | Loads more replies/posts for the focal thread (`bottom_cursor` / `reply_cursors`) or active timeline |
| `load_more_selected` | `["M"]` | Loads more replies for the currently focused root or nested post (expanding its `ShowMore` cursor or fetching its conversation replies inline) |
| `toggle_auto_refresh` | `["u"]` | Toggles background periodic auto-refresh on the active tab |
| `prev_subtab` / `next_subtab` | `["["]` / `["]"]` | Cycles route sub-tabs (`For You`/`Following`, `Posts`/`Replies`/`Media`/`Likes`, `Top`/`Latest`/`Media`, `Regional Trends`/`Explore` categories) |
| `toggle_location_picker` | `["L"]` | Opens/closes the searchable 467-WOEID location picker on `Trends` tabs |
| `refresh_stream` | `["r"]` | Refreshes the active X tab (or all child tabs of a merged X `Container`) |
| `toggle_pin_thread` | `["p"]` | Pins/unpins the active `ConversationThread` (or focused post) into `PinnedArchive` |

### X Composer & Post Actions (`category: "X Composer & Actions"`)
| Action ID | Default Sequences | Active in Input? | Behavior |
| :--- | :--- | :--- | :--- |
| `open_composer` | `["a"]` | No | Opens `"x_composer"` `DockablePanel` (`NewPost` target) and focuses body editor |
| `reply_focused_post` | `["q"]` | No | Opens `"x_composer"` targeting `Reply { status_id, author_handle }` |
| `quote_focused_post` | `["Q"]` | No | Opens `"x_composer"` targeting `Quote { status_id, author_handle }` |
| `like_focused_post` | `["f"]` | No | Optimistically likes/unlikes the focused post (`FavoriteTweet` / `UnfavoriteTweet`) |
| `bookmark_focused_post` | `["b"]` | No | Optimistically bookmarks/unbookmarks the focused post (`CreateBookmark` / `DeleteBookmark`) |
| `repost_focused_post` | `["R"]` | No | Opens inline `[Repost]` / `[Quote]` confirmation bar (or unreposts) on the focused post |
| `delete_focused_post` | `["D"]` | No | Opens inline delete confirmation bar on own focused post (`DeleteTweet`) |
| `submit_composer` | `["Ctrl+Enter", "Ctrl+s"]` | **Yes** | Uploads draft attachments and publishes the active composer draft |
| `toggle_composer_long_form` | `["Alt+m"]` | **Yes** | Toggles `280`-char standard mode vs `25,000`-char `CreateNoteTweet` long-form mode |
| `paste_composer_clipboard` | `["Alt+v"]` | **Yes** | Pastes clipboard image/file attachment or text into the active composer draft |
| `attach_composer_file` | `["Alt+a"]` | **Yes** | Opens file picker to attach an image/GIF/MP4 to the active composer draft |

---

## 5. Global Browser Shell Shortcuts (`bough_core::ShellCommand`)

| Action Key (`shell.json`) | Default Chords | Behavior |
| :--- | :--- | :--- |
| `navigate_back` / `navigate_forward` | `["Alt+["]` / `["Alt+]"]` | Per-tab `RouteHistory` Back / Forward |
| `select_next_tab` / `select_prev_tab` | `["Ctrl+Tab", "Ctrl+PageDown"]` / `["Ctrl+Shift+Tab", "Ctrl+PageUp"]` | Next / previous visible tab |
| `new_tab` / `new_private_tab` | `["Ctrl+t"]` / `["Ctrl+Alt+t"]` | New Blank tab / Private Tab (`🕶️`) + focus URL bar |
| `new_window` / `new_private_window` | `["Ctrl+n"]` / `["Ctrl+Alt+n"]` | New Window / Private Window |
| `move_tab_to_new_window` | `["Ctrl+Shift+w", "Alt+w"]` | Tears active tab subtree into a new window |
| `reopen_closed_tab` / `reopen_closed_window` | `["Ctrl+Shift+t"]` / `["Ctrl+Shift+n"]` | Reopens closed tab subtree / window |
| `new_container` | `["Alt+t", "Ctrl+Shift+g"]` | Creates Container folder tab + inline rename |
| `close_active_tab` / `close_child_tabs` | `["Ctrl+w", "x"]` / `["X", "Shift+x", "Ctrl+Alt+w"]` | Closes active tab subtree / child tabs |
| `close_subtree_dead_tabs` / `close_window_dead_tabs` | `["Alt+x"]` / `[]` | Closes 404'd tabs, promoting live children |
| `toggle_sidebar` / `rename_active_tab` / `focus_url_input` | `["Ctrl+b"]` / `["F2"]` / `["Ctrl+l"]` | Sidebar visibility / inline tab rename / URL bar focus |
| `collapse_active_tab` / `expand_active_tab` | `["h", "ArrowLeft"]` / `["l", "ArrowRight"]` | Collapses / expands tree branch |
| `increase_indent` / `decrease_indent` | `["Alt+L", "Ctrl+]", "Alt+Right"]` / `["Alt+H", "Ctrl+[", "Alt+Left"]` | Indents / outdents active tab |
| `move_tab_up` / `move_tab_down` | `["Alt+K", "Ctrl+Shift+Up", "Alt+Up"]` / `["Alt+J", "Ctrl+Shift+Down", "Alt+Down"]` | Reorders sibling tabs |
| `switch_parent_tab` / `child` / `prev_sibling` / `next_sibling` | `["Alt+p", "Alt+h", "Ctrl+1"]` / `["Alt+c", "Alt+l", "Ctrl+4"]` / `["Alt+k", "Ctrl+2"]` / `["Alt+j", "Ctrl+3"]` | Tree-relative tab jumps |
| `open_search` / `find_next` / `find_prev` | `["/", "Ctrl+Shift+f"]` / `["n"]` / `["N"]` | Bottom regex search bar & match stepping |
| `increase_ui_scale` / `decrease` / `reset` | `["Ctrl+=", "Ctrl++"]` / `["Ctrl+-", "Ctrl+_"]` / `["Ctrl+0"]` | Adjusts global `ui_scale` (`0.5x–2.5x`) |
| `open_settings` / `close_overlay` | `["Ctrl+,"]` / `["Escape"]` | Opens `SettingsWindow` / dismisses active overlay or panel |

---

## 6. Post Filter Engines

### 6.1 `ChanPlugin` 4chan X Filter Engine (`bough-plugin-chan::model::filter`)
- **14 Categories (`FilterField`):** `general`, `comment`, `subject`, `name`, `tripcode`, `uniqueid`, `postid`, `pass`, `capcode`, `flag`, `filename`, `dimensions`, `filesize`, `md5` (plus SHA-256 content hashes on LynxChan attachments).
- **Syntax & Qualifiers:** `/pattern/flags; [sites:4chan,8chan.moe; boards:g,v; exclude:b; op:only|no; file:only|no; type:subject,comment; highlight; top:yes;]`.
- **Behavior:** Matching `hide == true` rules omit posts/OP threads from `visible_post_indices` (skipped by `j`/`k`/`g`/`G`); `highlight` rules outline cards in `match_highlight`.

### 6.2 `XPlugin` Local Filter Engine (`bough-plugin-x::model::filter`)
- **Rule Kinds (`XFilterKind`):** `Keyword` (case-insensitive substring across post & quoted-post text), `Regex` (`regex::RegexBuilder` with `size_limit(1 << 20)` validated on entry), `Hashtag` (`#tag` normalized case-insensitively), and `Handle` (`@handle` matched against author, `reposted_by`, and quoted-post author).
- **Match Actions (`XFilterAction`):**
  - `Hide`: Completely omits matching `XCard`s from projected stream items (`j`/`k` skip them seamlessly).
  - `CollapseStub`: Replaces the card with a 1-line muted stub (`"Filtered post (@handle · matched <rule>)"`) expandable inline via click, `Enter`/`o`, or `e`.
- **Per-Tab Quick Filters & Sensitive Blur:** Toolbar/keybind toggles for `Hide Reposts` (`H`) and `Media Only` (`i`), plus `blur_sensitive_media` (default `true`, blurring thumbnails flagged `possibly_sensitive` until revealed per-tile).
