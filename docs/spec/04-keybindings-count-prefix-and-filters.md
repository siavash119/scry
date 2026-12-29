# 04 — Keybindings, CountPrefix & Filter Engines

## 1. Keybind Sequence Format & 4-Stage Scoped Resolution

### Sequence Syntax
A keybind sequence is a whitespace-separated list of chords (typically 1 chord, optionally multi-chord), formatted canonically in config as `[Ctrl+][Alt+][Shift+]<Key>`:
- Named keys: `Enter`, `Escape`, `Tab`, `Space`, `Backspace`, `Delete`, `Home`, `End`, `PageUp`, `PageDown`, `ArrowUp`, `ArrowDown`, `ArrowLeft`, `ArrowRight`, `F1`..`F12`.
- Printable shifted characters: Uppercase letters (`G`, `J`, `K`, `P`, `S`, `A`, `Y`, `Z`, `X`, `O`, `D`, `E`, `C`, `T`, `N`) and shifted punctuation (`{`, `}`, `/`, `+`, `_`) match without requiring an explicit `Shift+` prefix unless combined with `Ctrl` or `Alt` (e.g., `Ctrl+Shift+p`, `Alt+Shift+a`).
- **Platform Modifier Mapping & Display (macOS parity):**
  - The canonical primary modifier (`Ctrl`) in `shell.json` accepts **both** `Cmd` (`⌘`) and physical `Ctrl` (`⌃`) on macOS (while `Ctrl+Tab` / `Ctrl+Shift+Tab` remain on physical `Ctrl` because `Cmd+Tab` is reserved by macOS).
  - Keybind text input parsing accepts `Ctrl` / `Control` / `Cmd` / `Super` for the primary modifier and `Alt` / `Opt` / `Option` for the alternate modifier, normalizing back to canonical `Ctrl+` / `Alt+` when persisted so configs stay portable across operating systems.
  - UI display surfaces (`Settings`, `KeybindCheatSheet`, and exported cheat-sheet PNGs) render `Ctrl+` as `Cmd+` and `Alt+` as `Opt+` on macOS, except `Ctrl+Tab` and `Ctrl+Shift+Tab` which remain displayed as `Ctrl+Tab` / `Ctrl+Shift+Tab`.
- Every action may bind zero, one, or multiple sequences (`string[]`).

### `KeybindScope` & 4-Stage Dispatch Precedence
When a key press arrives, the runtime resolves it strictly in this order (first match wins):

1. **Stage 1 — Active Modal / Overlay Interception:**
   - If `QuickSwitcher`, `OpenTabsSearch`, `KeybindCheatSheet`, `MediaLightbox`, or a Keybind Capture Row is open, it consumes keys first (`Escape` always dismisses; `KeybindCheatSheet` also closes on its bound `toggle_keybind_help` chord when allowed while input-focused, such as `F1`).
2. **Stage 2 — Active `DockablePanel` Scope (`PanelKeybind` / `AnyPanel`):**
   - If a dockable panel is open and focused (or the binding is marked `allow_while_input_focused = true`), check panel-scoped bindings (e.g., `submit_composer` `Ctrl+Enter`/`Ctrl+s`, `paste_composer_clipboard` `Alt+v`, `attach_composer_file` `Alt+a`, `toggle_scratchpad` `Alt+n`).
3. **Stage 3 — `CountPrefix` Digit Accumulation (when no text input is focused):**
   - Digits `1`–`9` start or append to the pending numeric count; `0` appends to an already-started count (capped at 5 digits / `99,999`).
   - `Escape` or `Backspace` cancels/edits the pending count.
   - Any non-digit key dispatches while consuming and clearing `pending_count` (default `null` → `1`).
4. **Stage 4 — Shell (`ShellCommand`), Shared Stream (`SharedKeybind`), and Active Plugin Keybinds:**
   - When a text input is focused, **only** bindings with `allow_while_input_focused == true` (or `Escape` / modifier shortcuts like `Ctrl+f`, `Ctrl+l`, `Ctrl+Shift+p`) may fire; plain letter keys type into the input.
   - Precedence between user overrides and defaults: `shell_keybinds` / `stream_keybinds` / `plugin_keybinds` in `shell.json` replace the default sequence list for that action ID (an empty array `[]` explicitly unbinds the action).

---

## 2. Vim-Style `CountPrefix` Semantics

Three groups of actions consume an optional numeric `CountPrefix` (`N`):
- **Group 1 — Motion & Repetitive Navigation:**
  - `[N]j` (`stream_next`) / `[N]k` (`stream_prev`): Move focus by `N` items.
  - `[N]J` (`navigate_next_nested`) / `[N]K` (`navigate_prev_nested`): Move nested reply focus by `N`.
  - `[N]Ctrl+u` / `[N]Ctrl+d`: Scroll `N` pages.
  - `[N]ArrowUp` / `[N]ArrowDown`: Scroll `N` steps.
  - `[N]Ctrl+Shift+o` (`tab_jump_back`) / `[N]Ctrl+Shift+i` (`tab_jump_forward`): Step `N` entries back/forward in the window's `TabJumpList` (clamped).
- **Group 2 — Absolute Indexing:**
  - `[N]g` (`stream_top`) / `[N]G` (`stream_bottom`): Jump directly to 1-based stream item `#N` (clamped to `1..=len`). Without a prefix, `g` jumps to item `1` and `G` jumps to item `len`.
- **Group 3 — Attachment Indexing:**
  - `[N]e` (`toggle_inline_expand`), `[N]z` (`stream_zoom_media`), `[N]Z` (`stream_open_lightbox`), `[N]O` (`open_external_media`): Target the 1-based `N`-th media attachment on the focused card (clamped to `1..=attachments.len()`).
  - `[N]}` / `[N]{`: Advance/retreat focused attachment by `N` without scrolling the viewport unless cycling between already-expanded images.

---

## 3. All 58 `ShellCommand` Actions

| # | Action ID | Label | Category | Default Sequences |
|---|---|---|---|---|
| 1 | `select_next_tab` | Next Tab | Navigation & History | `Ctrl+Tab`, `Ctrl+PageDown`, `Ctrl+Alt+j` |
| 2 | `select_prev_tab` | Previous Tab | Navigation & History | `Ctrl+Shift+Tab`, `Ctrl+PageUp`, `Ctrl+Alt+k` |
| 3 | `tab_jump_back` | Jump Back in Tab Jump List | Navigation & History | `Ctrl+Shift+o` |
| 4 | `tab_jump_forward` | Jump Forward in Tab Jump List | Navigation & History | `Ctrl+Shift+i` |
| 5 | `switch_last_active_tab` | Switch to Last Active Tab | Navigation & History | `Ctrl+6` |
| 6 | `switch_parent_tab` | Switch to Parent Tab | Tree Structure | `Alt+p`, `Alt+h`, `Ctrl+1` |
| 7 | `switch_child_tab` | Switch to Child Tab | Tree Structure | `Alt+c`, `Alt+l`, `Ctrl+4` |
| 8 | `switch_prev_sibling_tab` | Switch to Previous Sibling Tab | Tree Structure | `Alt+k`, `Ctrl+2` |
| 9 | `switch_next_sibling_tab` | Switch to Next Sibling Tab | Tree Structure | `Alt+j`, `Ctrl+3` |
| 10 | `new_tab` | New Tab | Tabs & Windows | `Ctrl+t` |
| 11 | `new_private_tab` | New Private Tab | Tabs & Windows | `Ctrl+Alt+t` |
| 12 | `new_window` | New Window | Tabs & Windows | `Ctrl+n` |
| 13 | `new_private_window` | New Private Window | Tabs & Windows | `Ctrl+Alt+n` |
| 14 | `new_container` | New Container Tab | Tabs & Windows | `Alt+t`, `Ctrl+Shift+g` |
| 15 | `close_active_tab` | Close Active Tab | Tabs & Windows | `Ctrl+w`, `x` |
| 16 | `close_child_tabs` | Close Child Tabs | Tabs & Windows | `X`, `Ctrl+Alt+w` |
| 17 | `close_subtree_dead_tabs` | Close 404'd Threads in Subtree | Tabs & Windows | `Alt+x` |
| 18 | `close_window_dead_tabs` | Close All 404'd Threads in Window | Tabs & Windows | *(unbound)* |
| 19 | `reopen_closed_tab` | Reopen Closed Tab | Navigation & History | `Ctrl+Shift+t` |
| 20 | `reopen_closed_window` | Reopen Closed Window | Navigation & History | `Ctrl+Shift+n` |
| 21 | `move_tab_to_new_window` | Move Tab Subtree to New Window | Tabs & Windows | `Ctrl+Shift+w`, `Alt+w` |
| 22 | `clear_closed_history` | Clear Closed Tabs & Windows History | Navigation & History | *(unbound)* |
| 23 | `toggle_sidebar` | Toggle Sidebar | Search & Appearance | `Ctrl+b` |
| 24 | `move_tab_up` | Move Tab Up | Tree Structure | `Alt+Shift+k`, `Ctrl+Shift+ArrowUp`, `Alt+ArrowUp` |
| 25 | `move_tab_down` | Move Tab Down | Tree Structure | `Alt+Shift+j`, `Ctrl+Shift+ArrowDown`, `Alt+ArrowDown` |
| 26 | `increase_indent` | Indent Tab (Make Child) | Tree Structure | `Alt+Shift+l`, `Ctrl+]`, `Ctrl+ArrowRight`, `Alt+ArrowRight` |
| 27 | `decrease_indent` | Outdent Tab (Promote) | Tree Structure | `Alt+Shift+h`, `Ctrl+[`, `Ctrl+ArrowLeft`, `Alt+ArrowLeft` |
| 28 | `collapse_active_tab` | Collapse Tree Branch | Tree Structure | `Ctrl+Alt+h`, `ArrowLeft` |
| 29 | `expand_active_tab` | Expand Tree Branch | Tree Structure | `Ctrl+Alt+l`, `ArrowRight` |
| 30 | `rename_active_tab` | Rename Active Tab | Tabs & Windows | `F2` |
| 31 | `focus_url_input` | Focus URL Input | Navigation & History | `Ctrl+l` |
| 32 | `navigate_back` | Navigate Back in Tab History | Navigation & History | `Alt+[` |
| 33 | `navigate_forward` | Navigate Forward in Tab History | Navigation & History | `Alt+]` |
| 34 | `open_search` | Open In-Page Search Bar | Search & Appearance | `/`, `Ctrl+Shift+f` |
| 35 | `find_next` | Next Search Match | Search & Appearance | `n` |
| 36 | `find_prev` | Previous Search Match | Search & Appearance | `N` |
| 37 | `increase_ui_scale` | Increase UI & Font Scale | Search & Appearance | `Ctrl+=`, `Ctrl++` |
| 38 | `decrease_ui_scale` | Decrease UI & Font Scale | Search & Appearance | `Ctrl+-`, `Ctrl+_` |
| 39 | `reset_ui_scale` | Reset UI & Font Scale | Search & Appearance | `Ctrl+0` |
| 40 | `open_settings` | Open Settings | Search & Appearance | `Ctrl+,` |
| 41 | `open_archive` | Open Archive Explorer | Search & Appearance | `Ctrl+Shift+a` |
| 42 | `open_quick_switcher` | Open Quick Switcher | Search & Appearance | `Ctrl+Shift+k` |
| 43 | `search_open_tabs` | Search Across Open Tabs | Search & Appearance | `Ctrl+Alt+f` |
| 44 | `enter_hint_mode` | Enter Hint Mode | Search & Appearance | `Ctrl+Shift+u`, `;` |
| 45 | `toggle_keybind_help` | Toggle Keybind Cheat Sheet | Search & Appearance | `F1`, `?` |
| 46 | `toggle_bookmark` | Bookmark / Unbookmark Active Tab | Search & Appearance | `Ctrl+Shift+d` |
| 47 | `next_unread_tab` | Jump to Next Unread / Highlighted Tab | Search & Appearance | `Ctrl+Alt+u` |
| 48 | `close_overlay` | Close Overlay / Cancel | Search & Appearance | `Escape` |
| 49 | `promote_child_tabs` | Promote All Children | Tree Structure | `Ctrl+Alt+[` |
| 50 | `toggle_tab_selection` | Toggle Active Tab Selection | Tabs & Windows | `Ctrl+Alt+Shift+Space` |
| 51 | `select_next_tab_extend` | Extend Tab Selection Down | Tabs & Windows | `Ctrl+Alt+Shift+j`, `Ctrl+Shift+PageDown` |
| 52 | `select_prev_tab_extend` | Extend Tab Selection Up | Tabs & Windows | `Ctrl+Alt+Shift+k`, `Ctrl+Shift+PageUp` |
| 53 | `select_all_tabs` | Select All Visible Tabs | Tabs & Windows | *(unbound)* |
| 54 | `clear_tab_selection` | Clear Tab Selection | Tabs & Windows | *(unbound)* |
| 55 | `toggle_watch_tab` | Watch / Unwatch Tab | Tabs & Windows | `Ctrl+Alt+b` |
| 56 | `quit_application` | Quit Application | Tabs & Windows | `Ctrl+Shift+q` |
| 57 | `toggle_context_sidebar` | Toggle Info Sidebar | Search & Appearance | `Ctrl+Shift+b` |
| 58 | `toggle_minimap` | Toggle Minimap | Search & Appearance | `Alt+Shift+b` |

### `HintMode` (`enter_hint_mode`, Pre-Stage-1 Modal Interception)

- Entering `HintMode` (`Ctrl+Shift+u` or `;`, blocked whenever a text input or another modal has focus) collects visible-viewport `HintTarget`s (rich-text URLs & links across all 5 plugins and `UnifiedFeed`, quotes/backlinks/nested-reply quotes, and catalog tiles including inline `Load More`) and assigns strictly prefix-free `HintLabel`s generated from `ShellSettings.hint_label_alphabet` (default `"sadfjklewcmpgh"`, minimum 2 unique lowercase ASCII characters).
- When zero visible targets exist, the shell emits a `"No visible hints"` toast instead of entering an empty mode.
- While active, `HintMode` intercepts single-character keystrokes pre-Stage-1 so single-letter global shortcuts (`x`, `n`, `/`, etc.) are never stolen:
  - Exact prefix-free match fires immediately without `Enter`; `Backspace` edits the typed prefix; `Escape`, any non-matching character, scroll, tab switch, or window switch cancels immediately.
  - Final-key modifiers select activation semantics: **plain** = primary (internal Scry URL routing with external fallback / Chan inline quote nest / foreground catalog open), **`Shift`** = secondary (force external browser for URLs / Chan right-click jump-to-post / background catalog open), **`Ctrl`** = background child tab, **`Alt`** = copy canonical URL to clipboard (`"Copied URL"` toast).
  - Works in `PrivateTab` and `PrivateWindow` while preserving private contagion and keeping all hint state ephemeral.

---

## 4. All 61 `SharedKeybind` Actions

Shared across all stream-capable plugins (`chan`, `x`, `reddit`, `rss`, `hn`, `forum`, `notes`, and `UnifiedFeed`):

| # | Action ID | Label | Scope | Default Sequences |
|---|---|---|---|---|
| 1 | `stream_next` | Next Item | Tab | `j` |
| 2 | `stream_prev` | Previous Item | Tab | `k` |
| 3 | `stream_top` | Jump to Top | Tab | `g`, `Home` |
| 4 | `stream_bottom` | Jump to Bottom | Tab | `G`, `End` |
| 5 | `stream_align_top` | Align Focused Item to Top | Tab | `t` |
| 6 | `stream_align_bottom` | Align Focused Item to Bottom | Tab | `b` |
| 7 | `stream_scroll_up` | Scroll View Up | Tab | `ArrowUp` |
| 8 | `stream_scroll_down` | Scroll View Down | Tab | `ArrowDown` |
| 9 | `stream_page_up` | Scroll Page Up | Tab | `Ctrl+u`, `PageUp` |
| 10 | `stream_page_down` | Scroll Page Down | Tab | `Ctrl+d`, `PageDown` |
| 11 | `stream_jump_back` | Jump Backward in Stream | Tab | `Ctrl+o` |
| 12 | `stream_jump_forward` | Jump Forward in Stream | Tab | `Ctrl+i` |
| 13 | `toggle_post_nesting` | Toggle Inline Replies | Tab | `c` |
| 14 | `toggle_root_nesting` | Toggle Root Inline Replies | Tab | `C` |
| 15 | `navigate_next_nested` | Next Inline Nested Reply | Tab | `J`, `Shift+ArrowDown` |
| 16 | `navigate_prev_nested` | Previous Inline Nested Reply | Tab | `K`, `Shift+ArrowUp` |
| 17 | `close_focused_nested_post` | Close Focused Nested Reply | Tab | `d` |
| 18 | `jump_to_focused_nested_post` | Jump to Focused Nested Post | Tab | `T` |
| 19 | `stream_nest_parent` | Go to Parent Comment Level | Tab | `h` |
| 20 | `stream_nest_child` | Go Deeper into Child Replies | Tab | `l` |
| 21 | `stream_nest_root` | Return to Root Comment | Tab | `H` |
| 22 | `stream_nest_expand_subtree` | Expand Full Nested Reply Tree | Tab | `L` |
| 23 | `stream_activate` | Open Focused Item | Tab | `Enter`, `o` |
| 24 | `stream_open_background` | Open Focused Item in Background | Tab | `Alt+o` |
| 25 | `stream_open_private` | Open Focused Item in Private Tab | Tab | `Ctrl+Alt+o` |
| 26 | `stream_open_private_background` | Open Focused Item in Private Tab (Background) | Tab | `Alt+Shift+o`, `Ctrl+Alt+Shift+o` |
| 27 | `toggle_inline_expand` | Expand Focused Media | Tab | `e` |
| 28 | `toggle_post_attachments_expand` | Expand All Post Media | Tab | `Alt+e` |
| 29 | `toggle_all_inline_expand` | Expand All Stream Media | Tab | `E` |
| 30 | `stream_zoom_media` | Toggle 1:1 Media Zoom | Tab | `z` |
| 31 | `stream_open_lightbox` | Open Media Lightbox | Tab | `Z` |
| 32 | `navigate_prev_attachment` | Previous Media Attachment | Tab | `{` |
| 33 | `navigate_next_attachment` | Next Media Attachment | Tab | `}` |
| 34 | `open_external_media` | Open Media in External Player / Viewer | Tab | `O` |
| 35 | `open_in_browser` | Open in External Web Browser | Tab | `w` |
| 36 | `refresh_stream` | Refresh Stream | Tab | `r` |
| 37 | `toggle_auto_refresh` | Toggle Auto-Refresh | Tab | `u` |
| 38 | `toggle_media_only` | Toggle Media-Only Filter | Tab | `i` |
| 39 | `copy_post_text` | Copy Focused Post Text | Tab | `y` |
| 40 | `copy_post_media` | Copy Focused Media | Tab | `Y` |
| 41 | `copy_post_url` | Copy Focused Post URL | Tab | `Alt+y` |
| 42 | `focus_filter_input` | Focus Filter Input | Tab (input-allowed) | `Ctrl+f` |
| 43 | `delete_focused_post` | Delete Focused Post | Tab | `D`, `Delete` |
| 44 | `toggle_stream_selection` | Mark / Unmark Focused Card | Tab (input-allowed) | `Alt+s` |
| 45 | `clear_stream_selection` | Clear Marked Cards | Tab (input-allowed) | `Ctrl+Alt+s` |
| 46 | `toggle_selected_only` | Toggle Selected Cards Filter | Tab (input-allowed) | `Alt+Shift+v` |
| 47 | `screenshot_selected` | Screenshot Focused / Selected Card(s) | Tab | `P` |
| 48 | `screenshot_stream` | Screenshot Entire Stream | Tab (input-allowed) | `Ctrl+Shift+p` |
| 49 | `screenshot_save_as` | Save Screenshot As… | Tab (input-allowed) | `Alt+Shift+p` |
| 50 | `open_composer` | Open Composer / New Post | Tab | `a` |
| 51 | `reply_focused_post` | Reply / Quote Focused Post | Tab | `q` |
| 52 | `submit_composer` | Submit Composer Draft | AnyPanel (input-allowed) | `Ctrl+Enter`, `Ctrl+s` |
| 53 | `paste_composer_clipboard` | Paste Clipboard into Composer | AnyPanel (input-allowed) | `Alt+v` |
| 54 | `attach_composer_file` | Attach File to Composer | AnyPanel (input-allowed) | `Alt+a` |
| 55 | `toggle_archive_thread` | Archive / Unarchive Current Thread | Tab | `A` |
| 56 | `archive_thread_full_media` | Archive Full Media for Current Thread | Tab | `Alt+Shift+a` |
| 57 | `save_focused_media` | Quick-Save Focused Media | Tab | `S` |
| 58 | `save_focused_media_as` | Save Focused Media As… | Tab | `Alt+Shift+s` |
| 59 | `open_file_explorer` | Open Archive / Cache Folder in File Manager | Tab | `Ctrl+e` |
| 60 | `toggle_catalog` | Toggle Catalog View | Tab | `V` |
| 61 | `toggle_catalog_navigation_mode` | Toggle Catalog Grid Navigation | Tab | `Alt+Shift+g` |

### Plugin-Specific Keybinds (67 Actions Across 7 Plugins, Collision-Free with Shell & Shared)

#### `chan` Plugin (27 Actions)
| Section | Action ID | Scope | Default Sequences | Behavior |
|---|---|---|---|---|
| Post & Thread Navigation | `jump_to_new_posts` | Tab | `Alt+n` | Jump to first unread post in active thread |
| Post & Thread Navigation | `next_page` | Tab | `Alt+PageDown` | Next board index page |
| Post & Thread Navigation | `prev_page` | Tab | `Alt+PageUp` | Previous board index page |
| Post & Thread Navigation | `navigate_next_you_reply` | Tab | `]` | Jump to next `(You)` post or reply quoting `(You)` |
| Post & Thread Navigation | `navigate_prev_you_reply` | Tab | `[` | Jump to previous `(You)` post or reply quoting `(You)` |
| Post & Thread Navigation | `toggle_poster_id_highlight` | Tab | `I` | Toggle highlight on the focused post's `PosterId` (or clear active ID) |
| Post & Thread Navigation | `toggle_poster_id_filter` | Tab | `Alt+Shift+i` | Toggle filter-only narrowing (`[Only]`) on the active or focused `PosterId` |
| Post & Thread Navigation | `navigate_next_poster_id` | Tab | `>` | Jump to next post by the active (or focused) `PosterId` |
| Post & Thread Navigation | `navigate_prev_poster_id` | Tab | `<` | Jump to previous post by the active (or focused) `PosterId` |
| View Modes, Media & Appearance | `cycle_catalog_sort` | Tab | `s` | Cycle `Bump → Date → Replies → Images` |
| View Modes, Media & Appearance | `toggle_gallery` | Tab | `v` | Toggle Thread / Container Gallery mode |
| View Modes, Media & Appearance | `toggle_video_playback` | Tab | `Space` | Launch / toggle video playback |
| View Modes, Media & Appearance | `toggle_video_mute` | Tab | `m` | Toggle video mute |
| View Modes, Media & Appearance | `toggle_post_spoilers` | Tab | `Alt+r` | Toggle spoiler text reveal on focused post (or focused nested reply) |
| View Modes, Media & Appearance | `toggle_all_spoilers` | Tab | `Alt+Shift+r` | Toggle revealing all spoiler text across the active tab |
| Posting & (You) | `toggle_quick_reply` | Tab (input-allowed) | `Q` | Open/close tab-scoped `QuickReply` / `NewThread` panel |
| Posting & (You) | `toggle_post_you` | Tab | `Alt+Shift+y` | Toggle `(You)` ownership tracking in `archive.db` (`user_posts`) |
| Quick Reply Panel | `toggle_post_preview` | Panel(`quick_reply`, input-allowed) | `Ctrl+p` | Toggle Edit / Preview in `QuickReply` |
| Quick Reply Panel | `load_captcha` | Panel(`quick_reply`, input-allowed) | `Ctrl+r` | Load / reload CAPTCHA |
| Quick Reply Panel | `toggle_captcha_focus` | Panel(`quick_reply`, input-allowed) | `Ctrl+k` | Cycle editor ↔ CAPTCHA challenge focus |
| Quick Reply Panel | `qr_toggle_sage` | Panel(`quick_reply`, input-allowed) | `Alt+g` | Toggle `sage` option on draft |
| Quick Reply Panel | `qr_toggle_spoiler` | Panel(`quick_reply`, input-allowed) | `Alt+u` | Toggle spoiler attachment flag |
| Quick Reply Panel | `qr_toggle_randomize_filename` | Panel(`quick_reply`, input-allowed) | `Alt+f` | Toggle randomized upload filename |
| Quick Reply Panel | `qr_toggle_pin` | Panel(`quick_reply`, input-allowed) | `Alt+i` | Toggle keeping `QuickReply` open after submit |
| Quick Reply Panel | `qr_toggle_detach` | Panel(`quick_reply`, input-allowed) | `Alt+d` | Detach / dock `QuickReply` window |
| Filter & Refresh | `refresh_all_threads` | Tab | `R` | Refresh all live open thread tabs |
| Filter & Refresh | `scroll_post_body_bottom` | Tab | `B` | Scroll focused post body to bottom |

#### `x` Plugin (20 Actions)
| Section | Action ID | Scope | Default Sequences | Behavior |
|---|---|---|---|---|
| X Stream & Media | `activate_quoted_post` | Tab | `Alt+q` | Jump inline to quoted post (recording `StreamJumpList`) or open child conversation tab |
| X Stream & Media | `toggle_hide_reposts` | Tab | `Alt+r` | Toggle hiding pure reposts on active tab |
| X Stream & Media | `toggle_hide_before_op` | Tab | `B` | Toggle hiding conversation replies written strictly before OP (filters platform ads) |
| X Stream & Media | `toggle_thread_mode` | Tab | `v` | Toggle `ConversationThread` between `Nested` and `Flat` chronological mode |
| X Stream & Media | `load_more_focal` | Tab | `m` | Load more posts for focal thread/timeline |
| X Stream & Media | `load_more_selected` | Tab | `M` | Load more replies for focused root/nested post |
| X Stream & Media | `prev_subtab` | Tab | `[` | Previous route sub-tab (`For You`/`Following`, `Posts`/`Replies`/`Media`, `Top`/`Latest`/`Media`, `Trends`/`Explore`) |
| X Stream & Media | `next_subtab` | Tab | `]` | Next route sub-tab |
| X Stream & Media | `toggle_location_picker` | Tab | `Alt+Shift+t` | Open/close searchable 467-WOEID location picker on Regional Trends tabs (auto-focusing filter input) |
| X Stream & Media | `open_focused_author` | Tab | `Alt+u` | Open focused post's (or active nested reply's) author `UserProfile` in a new child tab |
| X Stream & Media | `open_focused_author_background` | Tab | `Alt+Shift+u` | Open focused post's (or active nested reply's) author `UserProfile` in a background child tab |
| X Stream & Media | `focus_x_search` | Tab | `Alt+/` | Focus and select all text in the live `"Search X…"` / `"Search @handle…"` toolbar input on `Search`, `Trends`, and `UserProfile` tabs |
| X Stream & Media | `view_post_quotes` | Tab | `Alt+Shift+q` | Open `XRoute::Search` for `quoted_tweet_id:<status_id>` (Latest) of the focused post in a new child tab |
| X Post Actions | `quote_focused_post` | Tab | `Q` | Open `"x_composer"` targeting Quote of focused post |
| X Post Actions | `like_focused_post` | Tab | `f` | Optimistically like/unlike focused post |
| X Post Actions | `bookmark_focused_post` | Tab | `s` | Optimistically bookmark/unbookmark focused post |
| X Post Actions | `repost_focused_post` | Tab | `R` | Open inline Repost/Quote confirmation bar (or unrepost) |
| X Post Actions | `toggle_pin_post` | Tab | `p` | Pin / archive focused individual X post |
| X Composer Panel | `toggle_composer_long_form` | Panel(`x_composer`, input-allowed) | `Alt+m` | Toggle 280-char standard vs. 25,000-char long-form mode |
| X Composer Panel | `reset_composer_to_new_post` | Panel(`x_composer`, input-allowed) | `Alt+Shift+n` | Reset an open Reply/Quote composer target back to a standalone New Post |

#### `reddit` Plugin (8 Actions)
| Action ID | Scope | Default Sequences | Behavior |
|---|---|---|---|
| `toggle_thread_mode` | Tab | `v` | Toggle `RedditCommentTree` between `Threaded` and `Flat` chronological view |
| `cycle_sort` | Tab | `s` | Cycle Subreddit (`Hot`/`New`/`Top`/`Rising`), Thread (`Best`/`Top`/`New`/`Controversial`/`Old`/`QA`), or Search sort |
| `cycle_time_range` | Tab | `p` | Cycle time range (`Hour`/`Day`/`Week`/`Month`/`Year`/`All`) on listings, profiles, and search |
| `prev_subtab` | Tab | `[` | Previous User profile tab (`Overview`/`Submitted`/`Comments`) |
| `next_subtab` | Tab | `]` | Next User profile tab |
| `load_more_listing` | Tab | `m` | Load next listing page |
| `toggle_post_spoilers` | Tab | `Alt+r` | Toggle spoiler text (and blurred spoiler submission media) reveal on focused post/comment |
| `toggle_all_spoilers` | Tab | `Alt+Shift+r` | Toggle revealing all spoilers across the active tab |

#### `rss` Plugin (4 Actions)
| Action ID | Scope | Default Sequences | Behavior |
|---|---|---|---|
| `toggle_entry_read` | Tab | `m` | Toggle read/unread state on focused feed entry |
| `toggle_unread_only` | Tab | `U` | Toggle unread-only filter on active feed or Subscriptions tab |
| `mark_all_read` | Tab | `R` | Mark all entries in active feed/subscriptions read |
| `toggle_subscribe` | Tab | `s` | Subscribe / unsubscribe current feed |

#### `notes` Plugin (1 Action)
| Action ID | Scope | Default Sequences | Behavior |
|---|---|---|---|
| `toggle_scratchpad` | Panel(`quick_note`, input-allowed) | `Alt+n` | Toggle `"quick_note"` scratchpad panel |

### Hacker News (`hn`)
| Action ID | Scope | Default | Description |
|---|---|---|---|
| `toggle_thread_mode` | Tab | `v` | Toggle Flat/Threaded comment view |
| `cycle_sort` | Tab | `s` | Cycle HN thread sort (`HN Order` / `Oldest` / `Newest`) or search sort (`Relevance` / `Date`) |
| `load_more_listing` | Tab | `m` | Load next 30 HN stories |
| `open_external_url` | Tab | `O` | Open the focused story's external article URL |

### Forums (`forum`)
| Action ID | Scope | Default | Description |
|---|---|---|---|
| `forum_next_page` | Tab | `]` | Load or jump to the next page of a forum listing or thread |
| `forum_prev_page` | Tab | `[` | Load or jump to the previous page of a forum thread |
| `forum_archive_all_pages` | Tab | `gA` | Fetch and archive remaining pages of the active forum thread (up to the page cap) |
| `toggle_post_spoilers` | Tab | `Alt+r` | Toggle spoiler text and BBCode spoiler blocks on focused post |
| `toggle_all_spoilers` | Tab | `Alt+Shift+r` | Toggle revealing all spoilers across the active forum thread |

### Built-In Surface Shortcuts (`ArchiveExplorer`, `Container`, & `MediaLightbox`)
- **`ArchiveExplorer` (`scry://archive`):** Supports `SharedKeybind`s (`j`/`k`/`g`/`G`/`ArrowUp`/`ArrowDown`/`PageUp`/`PageDown`/`Ctrl+o`/`Ctrl+i`/`t`/`b`, `Ctrl+f` & `/` focus search, `i` Full Media Only, `Ctrl+e` Open Folder, `Enter`/`o` open or confirm pending delete, `Alt+o`/`Ctrl+Alt+o`/`Alt+Shift+o`, `D` request delete, `Escape` cancel pending delete, `Alt+y` copy URL, `w` open in browser, `r` refresh) plus `[` / `]` (cycle plugin filter), `{` / `}` (cycle site filter), `Alt+[` / `Alt+]` (cycle board/container filter), `s` (cycle sort order), `v` (toggle `Search Bodies`), and `Alt+r` (rescan archive).
- **`Container` / `UnifiedFeed`:** Supports `SharedKeybind`s (including `Ctrl+f` filter focus) plus `v` (cycle `ContainerViewMode` when not claimed by a merged plugin) and `s` (toggle `UnifiedFeed` Newest/Oldest sort).
- **`MediaLightbox`:** `Escape` or `Z` closes; `f` toggles the right-edge thumbnail filmstrip (multi-item lightboxes); `Y` copies media; `Alt+y` copies URL; `S`/`Alt+Shift+s` saves media.

---

## 5. `CompiledTextMatcher` & Filter Rule Engines

### `CompiledTextMatcher`
Used by in-page search (`/`), toolbar filters (`Ctrl+f`), `FeedFilterRule`, and `XFilterRule`:
- **Literal mode (default):** Case-insensitive substring match.
- **Regex mode:** Activated when the pattern is wrapped in `/pattern/flags` (supporting `i` case-insensitive, `m` multi-line, `s` dot-all).
- **Safety invariant:** Regex compilation **MUST** enforce a bounded NFA/DFA size limit and fall back safely to literal matching or mark the rule invalid — never panic or suffer catastrophic backtracking (ReDoS).

### 4chan X Compatible Filter Engine (`chan` plugin)
Parses 4chan X filter syntax line-by-line:
- **14 Filter Categories (`FilterField`):** `general`, `comment`, `subject`, `name`, `tripcode`, `uniqueid`, `postid`, `pass`, `capcode`, `flag`, `filename`, `dimensions`, `filesize`, `md5` (plus SHA-256 content hashes on LynxChan attachments).
- **Syntax:** `/regex/flags; [sites:4chan,8chan.moe; boards:g,v; exclude:b; op:only|yes|no; file:only|no; type:subject,comment; stub|collapse_stub|highlight; top:yes|no]`
- Comments start with `#`.
- `stub:yes` (or `stub;` / `collapse_stub;`) replaces matched posts/threads with a collapsible one-line stub rather than hiding them completely; `stub:no` hides completely; `highlight;` outlines cards in `match_highlight`.
- `op:only` applies only to thread OPs (catalog/board view); `op:no` applies only to replies.
- `boards:` restricts to comma-separated board codes (supports `!board` negation).

### `FeedFilterRule` (`UnifiedFeed` & `x` / `reddit` / `rss`)
Each rule is `{ "pattern": string, "action": "hide" | "collapse_stub", "enabled": boolean }`:
- Evaluated in order against item author, title, and body text via `CompiledTextMatcher`.
- `"hide"` omits the card from the visible stream; `"collapse_stub"` renders a compact one-line expandable placeholder.
