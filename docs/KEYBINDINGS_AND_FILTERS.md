# Keybindings & Post Filter Engines Specification

This document specifies the four-stage scoped keyboard command engine (`Browser Shell` → `PanelKeybind`s → Plugin `Tab` → `SharedKeybind`s), multi-key chord sequence rules (`KeybindSequence`), `StreamJumpList` & viewport scroll state machines, the 4chan X-compatible post filter engine (`ChanPlugin`), and the local `XFilterRule` engine (`XPlugin`) in `scry`, `scry-chan`, and `scry-x`.

---

## 1. Four-Stage Scoped Keybinding Engine (`scry-core`, `scry-runtime` & Plugins)

### Dispatch Priority
1. **Standalone `SettingsWindow` Layer (when `SettingsWindow` holds OS focus):** Isolated from background browser windows: `Ctrl+Tab` / `Ctrl+PageDown` and `Ctrl+Shift+Tab` / `Ctrl+PageUp` cycle sections; `Escape` cancels an active `PendingSettingsReset` confirmation, live keybind recording, or uncommitted text draft first, else unfocuses an active text input, else closes `SettingsWindow`; `Ctrl+w` closes `SettingsWindow`.
2. **Browser Window Four-Stage `ShellCore` Dispatcher** *(preceded only by targeted modal/focus-cycle arbitration in `PluginCore::on_input(RawKeyPress)` for `QuickReply` `Tab`/`Shift+Tab` widget cycling, inline post-delete `Enter` confirmation, and mouseless CAPTCHA grid navigation — never intercepting `ShellCommand` or remappable plugin shortcuts)*:
   - **Stage 1 — `Browser Shell` (`ShellCommand` in `ShellSettings::shell_keybinds`, compiled onto `CompiledKeybinds<ShellCommand>`):** Global window, `TabTree`, `RouteHistory` (`Alt+[` / `Alt+]`), search, and UI-scale shortcuts across all browser windows. Never preempted by plugin keybinds.
   - **Stage 2 — Open `DockablePanel` `PanelKeybind`s (`KeybindScope::Panel(panel_key)` → `KeybindScope::AnyOpenPanel`):** Evaluates `CompiledScopedKeybinds::panel_maps[panel_key]` for plugins with that `panel_key` open in the focused window (prioritizing the active tab's plugin when multiple panels are open), followed by `SharedKeybind` `KeybindScope::AnyOpenPanel` bindings (`submit_composer`, `paste_composer_clipboard`, `attach_composer_file`) routed to the open composer panel's plugin. Detached `AuxiliaryWindow` panels evaluate their own `Panel(panel_key)` and `AnyOpenPanel` maps directly. **Never** evaluates `KeybindScope::Tab` shortcuts of non-active plugins.
   - **Stage 3 — Active Plugin's `KeybindScope::Tab` Bindings (`CompiledScopedKeybinds::tab_map`):** Evaluates domain-unique shortcuts (`v`, `s`, `Q`, `R`, `p`, `f`, `1`–`4`, `[` / `]`, etc.) declared by the focused tab's `PluginCore`.
   - **Stage 4 — `SharedKeybind` `KeybindScope::Tab` Bindings (`ShellSettings::stream_keybinds`):** Routed to `ShellCore`'s `UnifiedFeed` or `ArchiveExplorer` controller when active, or delivered as `PluginEvent::KeybindAction(action_id)` to the active `PluginCore` when `PluginCore::supports_shared_stream_keybinds()` returns `true` (`ChanPlugin`, `XPlugin`, `RedditPlugin`, `RssPlugin`, `NotesPlugin`).

### Chord & Sequence Format, Deduplication & Legacy Migration (`KeybindChord` & `KeybindSequence`)
- Persisted in `shell.json` (`shell_keybinds`, `stream_keybinds`, `plugin_keybinds`); canonically deduplicated via `deduplicate_keybind_sequences` (`KeybindSequence::parse` equality).
- Space-separated chords form a multi-key sequence (`"g g"`, canceled by `Escape`); comma-separated entries bind multiple alternatives (`"g, Home"`).
- Single uppercase ASCII letters (`"G"`, `"J"`, `"Q"`, `"R"`, `"D"`, `"H"`, `"L"`) or shifted punctuation (`"{"`, `"}"`) automatically normalize with `shift = true`.
- When a text input or editor has focus (`is_input_focused == true`), unmodified printable/navigation keys and standard clipboard/editing chords (`Ctrl+a/c/x/v/z/y`) are never intercepted (`is_editing_chord_blocked_in_input`), whereas `allow_while_input_focused: true` modifier chords (`Ctrl+Enter`, `Ctrl+s`, `Alt+v`, `Alt+a`, `Alt+m`, `Alt+g`, `Alt+u`, etc.) fire cleanly inside composer inputs.
- Exclusive conflict stripping (`assign_keybind_exclusive`) runs strictly within the edited scope (`shell_keybinds`, `stream_keybinds`, or `plugin_keybinds[plugin_id]`); cross-scope overlaps surface non-destructively as compact inline `⚠` pills with hover tooltips in `Settings → Keybindings`.
- `ShellSettings::migrate_legacy_keybinds()` automatically migrates legacy `plugin_keybinds["chan" | "x" | "notes"]` overrides (`navigate_next` → `stream_next`, `scroll_selected_to_top` → `stream_align_top`, `submit_post` → `submit_composer`, `new_note` → `open_composer`, etc.) into `stream_keybinds` on `shell.json` load and `SettingsBundle` import.

---

## 2. Canonical 57-Action `SharedKeybind` Registry (`scry_core::default_stream_keybind_specs()`)

Single-binding universal registry (`ShellSettings::stream_keybinds` / `SharedStreamAction`) shared across `ContainerViewMode::UnifiedFeed`, `ArchiveExplorer`, `ChanPlugin`, `XPlugin`, `RedditPlugin`, `RssPlugin`, and `NotesPlugin` (always visible in `Settings → Keybindings` under **Shared Stream & Composer**, including in standalone `scry-chan` and `scry-x`).

### Vim-Style `CountPrefix` (`0`–`9`, capped at `99_999`)
- When no text input or exclusive modal is focused, bare unmodified `1`–`9` starts a pending numeric `CountPrefix` (`0`–`9` appends; bare leading `0` is ignored; displayed subtly in the bottom-right HUD pill across `scry-iced` and `scry-egui`). `Escape` cancels and consumes the pending count; any dispatched action, unrecognized key, or text-input focus clears it.
- **Group 1 — 1-based absolute item jump:** `[count]g` and `[count]G` jump to the 1-based item index (clamped to `1..=len`), recording the departure in `StreamJumpList`.
- **Group 2 — Relative step counts:** `[count]` repeats stepping on `j`/`k`, `J`/`K`, `h`/`l`, `ArrowUp`/`ArrowDown`, `Ctrl+u`/`Ctrl+d`, `Ctrl+o`/`Ctrl+i`, `n`/`N`, `{`/`}`, and tab stepping (`Ctrl+Tab`/`Ctrl+Shift+Tab`, `Alt+j`/`Alt+k`).
- **Group 3 — Direct 1-based attachment targeting:** `[count]e` (expand/collapse), `[count]z` (1:1 zoom), and `[count]Z` (`MediaLightbox`) target attachment `#count` (clamped to `1..=attachments.len()`) directly across `XPlugin`, `ChanPlugin`, `RedditPlugin`, and `UnifiedFeed`.

### Stream Navigation (`category: "Stream Navigation"`, `KeybindScope::Tab` — 12 actions)
| Action ID (`STREAM_ACTION_*`) | Default Sequences | Behavior |
| :--- | :--- | :--- |
| `stream_next` | `["j"]` | Focuses next sibling at the current nesting level (root card when at root, same-parent sibling reply when at nested depth ≥ 1, clamping at sibling boundaries; paragraph stepping in `NotesPlugin`) and scrolls into view |
| `stream_prev` | `["k"]` | Focuses previous sibling at the current nesting level (clamping at sibling boundaries; paragraph stepping in `NotesPlugin`) and scrolls into view |
| `stream_top` | `["g", "Home"]` | Jumps to first visible item (`SnapTop`, recording `StreamJumpList` entry across all plugins including `NotesPlugin`) |
| `stream_bottom` | `["G", "End"]` | Jumps to last visible item (`SnapBottom`, recording `StreamJumpList` entry across all plugins including `NotesPlugin`) |
| `stream_align_top` | `["t"]` | Aligns top edge of focused card/reply/paragraph with top of viewport (`AlignEdge { align_top: true }`) |
| `stream_align_bottom` | `["b"]` | Aligns bottom edge of focused card/reply/paragraph with bottom of viewport (`AlignEdge { align_top: false }`) |
| `stream_scroll_up` | `["ArrowUp"]` | Scrolls viewport up by `80px` with viewport focus clamping |
| `stream_scroll_down` | `["ArrowDown"]` | Scrolls viewport down by `80px` with viewport focus clamping |
| `stream_page_up` | `["Ctrl+u", "PageUp"]` | Scrolls viewport up by `0.8 × viewport_height` with viewport focus clamping |
| `stream_page_down` | `["Ctrl+d", "PageDown"]` | Scrolls viewport down by `0.8 × viewport_height` with viewport focus clamping |
| `stream_jump_back` | `["Ctrl+o"]` (+ Mouse Back) | Steps backward in per-tab / per-container `StreamJumpList` (`(item_key, sub_focus, scroll_y)`) |
| `stream_jump_forward` | `["Ctrl+i"]` (+ Mouse Forward) | Steps forward in per-tab / per-container `StreamJumpList` |

### Inline Reply Nesting (`category: "Inline Reply Nesting"`, `KeybindScope::Tab` — 8 actions)
| Action ID (`STREAM_ACTION_*`) | Default Sequences | Behavior |
| :--- | :--- | :--- |
| `toggle_post_nesting` | `["c"]` | Nests/collapses direct replies beneath focused root card (`ChanPlugin`/`XPlugin`), toggles collapse of the top-level root comment branch (`RedditPlugin`; or all top-level comments on OP), or expands truncated OP comment on `ChanPlugin` Board/Archive |
| `toggle_sub_nesting` | `["C"]` | Nests/collapses sub-replies inline beneath focused nested reply/comment (`ChanPlugin`/`XPlugin`/`RedditPlugin`), or expands all OP comments on `ChanPlugin` Board/Archive |
| `navigate_next_nested` | `["J", "Shift+ArrowDown"]` | Steps focus DFS pre-order forward through visible nested replies (`XPlugin` falls back to `quoted_post` when unnested; `RedditPlugin` walks full-thread visible DFS) |
| `navigate_prev_nested` | `["K", "Shift+ArrowUp"]` | Steps focus DFS pre-order backward through visible nested replies |
| `stream_nest_parent` | `["h"]` | Steps focus one nesting level up (`child → parent → root/OP`; safe no-op at root/OP; steps back from `quoted_post` to root in `XPlugin`) |
| `stream_nest_child` | `["l"]` | Steps focus one nesting level deeper into the first direct child reply, auto-expanding/uncollapsing direct replies if needed (`XPlugin` falls back to embedded `quoted_post` when no replies exist; no-op on `ChanPlugin` Board/Archive) |
| `close_focused_nested_post` | `["d"]` | Collapses/dismisses the currently focused inline nested reply/comment and advances focus (`next sibling → prev sibling → parent → root/OP`) |
| `jump_to_focused_nested_post` | `["T"]` | Jumps root stream focus to the focused inline nested reply (recording `StreamJumpList` entry for `Ctrl+o` return), or opens cross-thread / child thread tab (`RedditPlugin` opens focused comment permalink in a child tab) |

### Media & Stream Actions (`category: "Media & Stream Actions"`, `KeybindScope::Tab` — 18 actions)
| Action ID (`STREAM_ACTION_*`) | Default Sequences | Behavior |
| :--- | :--- | :--- |
| `stream_activate` | `["Enter", "o"]` | Opens focused item/thread, expands collapsed filter/more-replies stub, or activates focused media |
| `stream_open_background` | `["Alt+o"]` | Opens focused item/thread in an unfocused background child tab |
| `stream_open_private` | `["Ctrl+Alt+o"]` | Opens focused item/thread in a focused `PrivateTab` (`🕶️`) child tab |
| `stream_open_private_background` | `["Alt+Shift+o", "Ctrl+Alt+Shift+o"]` | Opens focused item/thread in an unfocused background `PrivateTab` (`🕶️`) child tab |
| `toggle_inline_expand` | `["e"]` | Expands/collapses focused media attachment or tile (`Thumbnail ↔ Fit`) |
| `toggle_post_attachments_expand` | `["Alt+e"]` | Expands/collapses all media attachments/tiles on the focused card |
| `toggle_all_inline_expand` | `["E"]` | Expands/collapses all inline media across the active stream (`UnifiedFeed`, `ChanPlugin`, `XPlugin`, `RedditPlugin`, `RssPlugin`) |
| `stream_zoom_media` | `["z"]` | Toggles `Fit ↔ 1:1` (`FullResolution`) media zoom |
| `stream_open_lightbox` | `["Z"]` | Opens focused stream image in the in-window `MediaLightbox` overlay (`Prev`/`Next` stepping, `Fit ↔ 1:1` zoom, `SavedMedia` export) |
| `navigate_prev_attachment` | `["{", "Shift+ArrowLeft"]` | Cycles intra-card attachment/tile focus backward |
| `navigate_next_attachment` | `["}", "Shift+ArrowRight"]` | Cycles intra-card attachment/tile focus forward |
| `open_external_media` | `["O"]` | Opens media in external viewer / native media player (`yt-dlp` download+archive+play or direct link on `XPlugin`) |
| `open_in_browser` | `["w"]` | Opens canonical thread/post/item URL in external web browser (`CrossUrlMode::ForceExternal`) |
| `refresh_stream` | `["r"]` | Refreshes active stream tab (or all child tabs of a `Container`) |
| `toggle_auto_refresh` | `["u"]` | Toggles periodic background auto-refresh on the active tab |
| `toggle_media_only` | `["i"]` | Toggles filtering the active stream to items with media attachments |
| `copy_post_text` | `["y"]` | Copies focused card's cleaned text (or `target_url` fallback in `UnifiedFeed`) to clipboard |
| `copy_post_media` | `["Y"]` | Copies focused original media attachment (image/file or media URL) to clipboard |
| `copy_post_url` | `["Alt+y"]` | Copies focused post/thread/item canonical URL to clipboard |
| `focus_filter_input` | `["Ctrl+f"]` | Focuses the active tab's toolbar filter input |
| `delete_focused_post` | `["D", "Delete"]` | Opens inline post deletion confirmation (`(You)` / own `twid` post) or deletes archived thread |

### Screenshots & Selection (`category: "Screenshots & Selection"`, `KeybindScope::Tab` — 6 actions)
| Action ID (`STREAM_ACTION_*`) | Active in Input? | Default Sequences | Behavior |
| :--- | :--- | :--- | :--- |
| `toggle_stream_selection` | **Yes** | `["Alt+s"]` | Marks/unmarks focused root card in per-tab `StreamSelection` |
| `clear_stream_selection` | **Yes** | `["Ctrl+Alt+s"]` | Clears all marked cards in `StreamSelection` (exiting `SelectedOnly` filter if active) |
| `toggle_selected_only` | **Yes** | `["Alt+Shift+v"]` | Toggles filtering the active stream (`UnifiedFeed`, `ChanPlugin`, `XPlugin`, `RedditPlugin`, `RssPlugin`) to marked cards |
| `screenshot_selected` | No | `["P"]` | Captures offscreen PNG `StreamScreenshot` of marked cards (or focused card + expanded replies/media) across `ChanPlugin`, `XPlugin`, `RedditPlugin`, `RssPlugin`, and `UnifiedFeed` |
| `screenshot_stream` | **Yes** | `["Ctrl+Shift+p"]` | Captures full-height offscreen PNG `StreamScreenshot` of the visible stream |
| `screenshot_save_as` | **Yes** | `["Alt+Shift+p"]` | Opens save-as file dialog and captures PNG `StreamScreenshot` to the chosen path |

### Composer & Replies (`category: "Composer & Replies"` — 2 `Tab` + 3 `AnyOpenPanel` actions)
| Action ID (`STREAM_ACTION_*`) | Scope | Active in Input? | Default Sequences | Behavior |
| :--- | :--- | :--- | :--- | :--- |
| `open_composer` | `Tab` | No | `["a"]` | Opens `QuickReply` (`ChanPlugin`), `XComposer` `NewPost` (`XPlugin`), or creates a new note child tab (`NotesPlugin`) |
| `reply_focused_post` | `Tab` | No | `["q"]` | Quotes focused post in `QuickReply` (`ChanPlugin`), replies in `XComposer` (`XPlugin`), or toggles `"quick_note"` scratchpad (`NotesPlugin`) |
| `submit_composer` | `AnyOpenPanel` | **Yes** | `["Ctrl+Enter", "Ctrl+s"]` | Submits active `QuickReply` draft, publishes `XComposer` draft, or appends `"quick_note"` scratchpad to active note |
| `paste_composer_clipboard` | `AnyOpenPanel` | **Yes** | `["Alt+v"]` | Pastes clipboard image/file attachment or text into open `QuickReply` or `XComposer` |
| `attach_composer_file` | `AnyOpenPanel` | **Yes** | `["Alt+a"]` | Opens file picker to attach media to open `QuickReply` or `XComposer` |

### Archiving (`category: "Archiving"`, `KeybindScope::Tab` — 5 actions)
| Action ID (`STREAM_ACTION_*`) | Default Sequences | Behavior |
| :--- | :--- | :--- |
| `toggle_archive_thread` | `["A"]` | 1-click archives/unarchives the current thread/feed (`ThreadArchive` ↔ `RollingCache` / RAM; disabled in `PrivateTab`s) across `ChanPlugin`, `XPlugin`, `RedditPlugin`, and `RssPlugin` |
| `archive_thread_full_media` | `["Alt+Shift+a"]` | Upgrades the current thread/feed to a `FullMediaArchive` by downloading all original attachments in the background (disabled in `PrivateTab`s) |
| `save_focused_media` | `["S"]` | Quick-saves the focused original media attachment (image/GIF/video) directly into `SavedMedia` (`<data_dir>/saved_media/` or override) with a collision-safe filename; works in `PrivateTab`s |
| `save_focused_media_as` | `["Alt+Shift+s"]` | Opens an OS Save As… dialog to export the focused original media attachment to any user-chosen path (same flow as clicking the card's `💾` button); works in `PrivateTab`s |
| `open_file_explorer` | `["Ctrl+e"]` | Opens the most specific existing local folder (`ThreadArchive` → `RollingCache` → `SavedMedia` / archive root) in the OS file manager without creating empty folders (no-op in `PrivateTab`s) |

---

## 3. `ChanPlugin`-Unique Keybindings (`scry-plugin-chan::model::command`)

`ChanPlugin` opts into all 57 `SharedKeybind`s above and declares **24 imageboard-specific actions** across 5 Title-Case sections:

| Section | Action ID | Scope | Default Sequences | Behavior |
| :--- | :--- | :--- | :--- | :--- |
| **Post & Thread Navigation** | `jump_to_new_posts` | `Tab` | `["Alt+n"]` | Jumps to first unread post in active thread |
| | `next_page` / `prev_page` | `Tab` | `["L"]` / `["H"]` | Steps Board Index pages forward / backward |
| | `navigate_next_you_reply` / `prev` | `Tab` | `["]"]` / `["["]` | Jumps to next / previous `(You)` post or reply quoting `(You)` |
| **View Modes, Media & Appearance** | `toggle_catalog` | `Tab` | `["V"]` | Toggles Board Index ↔ Catalog grid |
| | `cycle_catalog_sort` | `Tab` | `["s"]` | Cycles `Bump → Date → Replies → Images` |
| | `toggle_gallery` | `Tab` | `["v"]` | Toggles Thread / Container Gallery mode |
| | `toggle_video_playback` / `mute` | `Tab` | `["Space"]` / `["m"]` | Launches/toggles video playback / mute |
| **Posting & (You)** | `toggle_quick_reply` | `Tab` | `["Q"]` | Opens/closes tab-scoped `QuickReply` / `NewThread` composer |
| | `toggle_post_you` | `Tab` | `["Alt+Shift+y"]` | Toggles `(You)` ownership tracking in `archive.db` (`user_posts`) |
| **Quick Reply Panel** | `toggle_post_preview` | `Panel("quick_reply")` | `["Ctrl+p"]` | Toggles Edit / Preview in `QuickReply` (`allow_while_input_focused: true`) |
| | `load_captcha` | `Panel("quick_reply")` | `["Ctrl+r"]` | Loads / reloads CAPTCHA (`allow_while_input_focused: true`) |
| | `toggle_captcha_focus` | `Panel("quick_reply")` | `["Ctrl+k"]` | Cycles editor ↔ CAPTCHA challenge focus (`allow_while_input_focused: true`) |
| | `qr_toggle_sage` | `Panel("quick_reply")` | `["Alt+g"]` | Toggles `sage` option on `QuickReply` draft (`allow_while_input_focused: true`) |
| | `qr_toggle_spoiler` | `Panel("quick_reply")` | `["Alt+u"]` | Toggles spoiler attachment flag (`allow_while_input_focused: true`) |
| | `qr_toggle_randomize_filename` | `Panel("quick_reply")` | `["Alt+f"]` | Toggles randomized upload filename (`allow_while_input_focused: true`) |
| | `qr_toggle_pin` | `Panel("quick_reply")` | `["Alt+i"]` | Toggles keeping `QuickReply` open after submitting (`keep_open`, `allow_while_input_focused: true`) |
| | `qr_toggle_detach` | `Panel("quick_reply")` | `["Alt+d"]` | Detaches / docks `QuickReply` window (`allow_while_input_focused: true`) |
| **Filter, Archive & Refresh** | `refresh_all_threads` | `Tab` | `["R"]` | Refreshes all live open Thread tabs |
| | `archive_cycle_board` | `Tab` | `["B"]` | Cycles board filter in Archive Explorer |
| | `archive_rescan` / `archive_toggle_full_media` | `Tab` | `["Alt+r"]` / `["F"]` | Rescans local archive / toggles `Full Media` archive filter |

---

## 4. `XPlugin`, `RedditPlugin`, `RssPlugin`, & `NotesPlugin`-Unique Scoped Keybindings

### 4.1 `XPlugin` (`scry-plugin-x::core` — opts into all 57 `SharedKeybind`s + 14 unique actions)
| Section | Action ID | Scope | Default Sequences | Behavior |
| :--- | :--- | :--- | :--- | :--- |
| **X Stream & Media** | `activate_quoted_post` | `Tab` | `["Alt+q"]` | Jumps inline to quoted post (recording `StreamJumpList` entry) if present in stream, else opens child `ConversationThread` tab |
| | `toggle_hide_reposts` | `Tab` | `["H"]` | Toggles hiding pure reposts (`reposted_by.is_some()`) on active tab |
| | `toggle_hide_before_op` | `Tab` | `["B"]` | Toggles hiding conversation replies written strictly before OP (`hide_posts_before_op`, filtering injected platform ads) |
| | `toggle_thread_mode` | `Tab` | `["v"]` | Toggles `ConversationThread` between unindented `Nested` (`ChanPlugin`-style) mode and `Flat` chronological mode |
| | `load_more_focal` / `load_more_selected` | `Tab` | `["m"]` / `["M"]` | Loads more posts for focal thread/timeline (`m`) or selected root/nested post (`M`) |
| | `prev_subtab` / `next_subtab` | `Tab` | `["["]` / `["]"]` | Cycles route sub-tabs (`For You`/`Following`, `Posts`/`Replies`/`Media`/`Likes`, `Top`/`Latest`/`Media`, `Regional Trends`/`Explore`) |
| | `toggle_location_picker` | `Tab` | `["L"]` | Opens/closes searchable 467-WOEID location picker on `Trends` tabs |
| **X Post Actions** | `quote_focused_post` | `Tab` | `["Q"]` | Opens `"x_composer"` targeting `Quote { status_id, author_handle }` |
| | `like_focused_post` | `Tab` | `["f"]` | Optimistically likes/unlikes focused post (`FavoriteTweet` / `UnfavoriteTweet`) |
| | `bookmark_focused_post` | `Tab` | `["s"]` | Optimistically bookmarks/unbookmarks focused post (`CreateBookmark` / `DeleteBookmark`) |
| | `repost_focused_post` | `Tab` | `["R"]` | Opens inline `[Repost]` / `[Quote]` confirmation bar (or unreposts) on focused post |
| **X Composer Panel** | `toggle_composer_long_form` | `Panel("x_composer")` | `["Alt+m"]` | Toggles `280`-char standard mode vs `25,000`-char `CreateNoteTweet` long-form mode (`allow_while_input_focused: true`) |

### 4.2 `RedditPlugin` (`scry-plugin-reddit::core` — opts into all 57 `SharedKeybind`s + 1 unique action)
- `toggle_thread_mode` (`Tab`, `["v"]`, category `"Reddit"`): Toggles `RedditCommentTree` between `Threaded` and `Flat` chronological view.

### 4.3 `RssPlugin` (`scry-plugin-rss::core` — opts into all 57 `SharedKeybind`s + 2 unique actions)
- `toggle_entry_read` (`Tab`, `["m"]`, category `"RSS"`): Toggles read/unread state on the focused `FeedEntry`.
- `toggle_unread_only` (`Tab`, `["U"]`, category `"RSS"`): Toggles unread-only filtering on the active feed or `Subscriptions` tab.

### 4.4 `NotesPlugin` (`scry-plugin-notes` — opts into `SharedKeybind` + 1 unique panel action)
- Uses `SharedKeybind` `stream_top` (`g, Home`), `stream_bottom` (`G, End`), `stream_jump_back` / `stream_jump_forward` (`Ctrl+o` / `Ctrl+i`, stepping paragraph-indexed `StreamJumpList` entries recorded across multi-paragraph search jumps), `open_composer` (`a`, opens new note child tab), `reply_focused_post` (`q`, toggles `"quick_note"` scratchpad panel), and `submit_composer` (`Ctrl+Enter, Ctrl+s`, appends `"quick_note"` draft to active note).
- Unique `Panel("quick_note")` action (`category: "Quick Note Panel"`): `toggle_scratchpad` (`["Alt+n"]`, `allow_while_input_focused: true`) — toggles the `"quick_note"` `DockablePanel`.

---

## 5. Global Browser Shell Shortcuts (`scry_core::ShellCommand` — 42 actions)

Grouped under 4 Title-Case `SectionHeader` categories (`scry_core::shell_command_category`):

| Category | Action Key (`shell.json`) | Default Chords | Behavior |
| :--- | :--- | :--- | :--- |
| **Navigation & History** | `focus_url_input` | `["Ctrl+l"]` | Focuses sidebar URL bar and selects text |
| | `navigate_back` / `navigate_forward` | `["Alt+["]` / `["Alt+]"]` | Per-tab `RouteHistory` Back / Forward |
| | `select_next_tab` / `select_prev_tab` | `["Ctrl+Tab", "Ctrl+PageDown"]` / `["Ctrl+Shift+Tab", "Ctrl+PageUp"]` | Next / previous visible tab |
| | `reopen_closed_tab` / `reopen_closed_window` | `["Ctrl+Shift+t"]` / `["Ctrl+Shift+n"]` | Reopens closed tab subtree / window |
| | `clear_closed_history` | `[]` | Clears closed tabs & windows undo stacks |
| **Tabs & Windows** | `new_tab` / `new_private_tab` | `["Ctrl+t"]` / `["Ctrl+Alt+t"]` | New Blank tab / Private Tab (`🕶️`) + focus URL bar |
| | `new_window` / `new_private_window` | `["Ctrl+n"]` / `["Ctrl+Alt+n"]` | New Window / Private Window |
| | `new_container` | `["Alt+t", "Ctrl+Shift+g"]` | Creates Container folder tab + inline rename |
| | `close_active_tab` / `close_child_tabs` | `["Ctrl+w", "x"]` / `["X", "Ctrl+Alt+w"]` | Closes active tab subtree / child tabs |
| | `close_subtree_dead_tabs` / `close_window_dead_tabs` | `["Alt+x"]` / `[]` | Closes 404'd tabs, promoting live children |
| | `move_tab_to_new_window` / `rename_active_tab` | `["Ctrl+Shift+w", "Alt+w"]` / `["F2"]` | Tears active tab subtree into new window / inline tab rename |
| **Tree Structure** | `switch_parent_tab` / `switch_child_tab` | `["Alt+p", "Alt+h", "Ctrl+1"]` / `["Alt+c", "Alt+l", "Ctrl+4"]` | Jumps to parent / first child tab |
| | `switch_prev_sibling_tab` / `switch_next_sibling_tab` | `["Alt+k", "Ctrl+2"]` / `["Alt+j", "Ctrl+3"]` | Jumps to previous / next sibling tab |
| | `move_tab_up` / `move_tab_down` | `["Alt+Shift+k", "Ctrl+Shift+ArrowUp", "Alt+ArrowUp"]` / `["Alt+Shift+j", "Ctrl+Shift+ArrowDown", "Alt+ArrowDown"]` | Reorders sibling tabs |
| | `increase_indent` / `decrease_indent` | `["Alt+Shift+l", "Ctrl+]", "Ctrl+ArrowRight", "Alt+ArrowRight"]` / `["Alt+Shift+h", "Ctrl+[", "Ctrl+ArrowLeft", "Alt+ArrowLeft"]` | Indents / outdents active tab |
| | `collapse_active_tab` / `expand_active_tab` | `["Ctrl+Alt+h", "ArrowLeft"]` / `["Ctrl+Alt+l", "ArrowRight"]` | Collapses / expands tree branch |
| **Search & Appearance** | `open_search` / `find_next` / `find_prev` | `["/", "Ctrl+Shift+f"]` / `["n"]` / `["N"]` | Bottom regex search bar & match stepping |
| | `toggle_sidebar` | `["Ctrl+b"]` | Toggles left Tree Style Tab sidebar |
| | `increase_ui_scale` / `decrease` / `reset` | `["Ctrl+=", "Ctrl++"]` / `["Ctrl+-", "Ctrl+_"]` / `["Ctrl+0"]` | Adjusts global `ui_scale` (`0.5x–2.5x`) |
| | `open_settings` / `open_archive` | `["Ctrl+,"]` / `["Ctrl+Shift+a"]` | Opens `SettingsWindow` / `ArchiveExplorer` (`scry://archive`) |
| | `open_quick_switcher` / `toggle_bookmark` | `["Ctrl+Shift+k"]` / `["Ctrl+Shift+d"]` | Opens `QuickSwitcher` / bookmarks or unbookmarks active tab |
| | `next_unread_tab` / `close_overlay` | `["Ctrl+Alt+u"]` / `["Escape"]` | Jumps to next unread/highlighted tab / dismisses active overlay or panel |

---

## 6. Unified `CompiledTextMatcher` Search & Content Filter Engines

### 6.0 Shared `CompiledTextMatcher`, `/regex/i` + Unicode Search Parity, & `StreamJumpList` Restoration (`scry-runtime::text_matcher`)
- In-page `SearchBar` (`/`, `Ctrl+Shift+f`, `n`, `N`), toolbar quick-filter bars (`UnifiedFeed`, `ChanPlugin`), `UnifiedFeed` `FeedFilterRule`s, `ChanPlugin` pre-compiled `FilterRule`s, and `XPlugin` `XFilterRule`s all evaluate through `CompiledTextMatcher` (`DEFAULT_REGEX_SIZE_LIMIT = 1 << 20`, `/pattern/flags` slash-regex syntax with graceful Unicode case-insensitive literal fallback on invalid regex, plus `find_ranges` byte-span extraction for inline `RichTextSpan` match highlights across `scry-iced` and `scry-egui`).
- Stepping search matches (`n` / `N` or `SearchBar` Next/Prev) records pre-jump `(item_key, sub_focus, scroll_y)` entries in `StreamJumpList` across `UnifiedFeed`, `ChanPlugin`, `XPlugin`, and `NotesPlugin`, so `Ctrl+o` / `Ctrl+i` (and Mouse Back / Forward) restore prior focus and scroll positions uniformly.

### 6.1 `ChanPlugin` 4chan X Filter Engine (`scry-plugin-chan::model::filter`)
- **14 Categories (`FilterField`):** `general`, `comment`, `subject`, `name`, `tripcode`, `uniqueid`, `postid`, `pass`, `capcode`, `flag`, `filename`, `dimensions`, `filesize`, `md5` (plus SHA-256 content hashes on LynxChan attachments).
- **Syntax & Qualifiers:** `/pattern/flags; [sites:4chan,8chan.moe; boards:g,v; exclude:b; op:only|no; file:only|no; type:subject,comment; stub | collapse_stub | highlight; top:yes;]`.
- **Behavior:** Rules pre-compile once on settings load/edit (`compiled_filters`) with zero per-frame regex compilation. Matching `FilterAction::Hide` rules omit posts/OP threads from `visible_post_indices` (skipped by `j`/`k`/`g`/`G`); `FilterAction::CollapseStub` (`stub;` or `collapse_stub;`) renders a compact 1-line `CollapsedCardStubSpec` expandable/collapsible inline via click, `Enter`/`o`, or `e`; `FilterAction::Highlight` (`highlight;`) outlines cards in `match_highlight`.

### 6.2 `XPlugin` Local Filter Engine (`scry-plugin-x::model::filter`) & `UnifiedFeed` Filter Rules (`ShellSettings::unified_feed_filter_rules`)
- **`XPlugin` Rule Kinds (`XFilterKind`):** `Keyword` (Unicode case-insensitive substring across post & quoted-post text), `Regex` (`CompiledTextMatcher` with `DEFAULT_REGEX_SIZE_LIMIT` validated on entry), `Hashtag` (`#tag` normalized case-insensitively), and `Handle` (`@handle` matched against author, `reposted_by`, and quoted-post author). Editable via Quick-Add, compact per-rule toggles, or bulk two-way synced `x_filter_rules_text` `TextArea` (`/pattern/flags; stub`, `#hashtag; hide`, `@handle; stub`, `keyword; hide`, `# disabled: ...`, `# comments`).
- **`UnifiedFeed` Content Filter Rules (`FeedFilterRule`):** Configured in `Settings → Appearance → Unified Feed Content Filters` (`pattern` supporting plain keywords, `#hashtags`, `@handles`, or `/regex/flags`, paired with `FeedFilterAction::Hide` or `FeedFilterAction::CollapseStub`, with two-way synced `unified_feed_filter_rules_text` `TextArea`), plus live per-container quick-filter input.
- **Match Actions (`XFilterAction` / `FeedFilterAction`):**
  - `Hide`: Completely omits matching cards from projected stream items (`j`/`k` skip them seamlessly).
  - `CollapseStub`: Replaces the card with a 1-line muted `UniversalCard` stub expandable inline via click, `Enter`/`o`, or `e` (preserved identically in offscreen `UnifiedFeed` screenshots when unexpanded).
- **Per-Tab Quick Filters & Sensitive Blur:** Toolbar/keybind toggles for `Hide Reposts` (`H`), `Media Only` (`i`), and `Selected Only` (`Alt+Shift+v`), plus `blur_sensitive_media` (default `true`, blurring thumbnails flagged `possibly_sensitive` until revealed per-tile).
