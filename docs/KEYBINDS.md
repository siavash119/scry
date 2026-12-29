# scry Keyboard Shortcuts Reference

Press **`F1`** or **`?`** inside scry at any time for a live, searchable cheat sheet reflecting your active plugin and custom bindings, or export a PNG with:

```bash
scry keybinds --png keybinds.png --all --theme tokyo-night
```

All shortcuts below are customizable in **Settings → Keybindings** (`Ctrl+,`). Numeric count prefixes (`[N]j`, `[N]k`, `[N]g`, `[N]G`, `[N]e`, `[N]z`, `[N]Z`, `[N]{`, `[N]}`) repeat motions or target 1-based items/attachments.

---

## Navigation, Tabs & Windows (Global)

### Tabs & Windows

| Shortcut | Action | Action ID |
|---|---|---|
| `Ctrl+t` | New Tab | `new_tab` |
| `Ctrl+Alt+t` | New Private Tab | `new_private_tab` |
| `Ctrl+n` | New Window | `new_window` |
| `Ctrl+Alt+n` | New Private Window | `new_private_window` |
| `Alt+t`, `Ctrl+Shift+g` | New Container Tab | `new_container` |
| `Ctrl+w`, `x` | Close Active Tab | `close_active_tab` |
| `X`, `Ctrl+Alt+w` | Close Child Tabs | `close_child_tabs` |
| `Alt+x` | Close 404'd Threads in Subtree | `close_subtree_dead_tabs` |
| *(unbound)* | Close All 404'd Threads in Window | `close_window_dead_tabs` |
| `Ctrl+Shift+w`, `Alt+w` | Move Tab Subtree to New Window | `move_tab_to_new_window` |
| `F2` | Rename Active Tab | `rename_active_tab` |
| `Ctrl+Alt+b` | Watch / Unwatch Tab | `toggle_watch_tab` |
| `Ctrl+Alt+Shift+Space` | Toggle Active Tab Selection | `toggle_tab_selection` |
| `Ctrl+Alt+Shift+j`, `Ctrl+Shift+PageDown` | Extend Tab Selection Down | `select_next_tab_extend` |
| `Ctrl+Alt+Shift+k`, `Ctrl+Shift+PageUp` | Extend Tab Selection Up | `select_prev_tab_extend` |
| *(unbound)* | Select All Visible Tabs | `select_all_tabs` |
| *(unbound)* | Clear Tab Selection | `clear_tab_selection` |
| `Ctrl+Shift+q` | Quit Application | `quit_application` |

### Tab Navigation & History

| Shortcut | Action | Action ID |
|---|---|---|
| `Ctrl+Tab`, `Ctrl+PageDown`, `Ctrl+Alt+j` | Next Tab | `select_next_tab` |
| `Ctrl+Shift+Tab`, `Ctrl+PageUp`, `Ctrl+Alt+k` | Previous Tab | `select_prev_tab` |
| `Ctrl+6` | Switch to Last Active Tab | `switch_last_active_tab` |
| `Ctrl+Shift+o` | Jump Back in Tab Jump List | `tab_jump_back` |
| `Ctrl+Shift+i` | Jump Forward in Tab Jump List | `tab_jump_forward` |
| `Ctrl+Shift+t` | Reopen Closed Tab | `reopen_closed_tab` |
| `Ctrl+Shift+n` | Reopen Closed Window | `reopen_closed_window` |
| *(unbound)* | Clear Closed Tabs & Windows History | `clear_closed_history` |
| `Ctrl+l` | Focus URL Input | `focus_url_input` |
| `Alt+[` | Navigate Back in Tab History | `navigate_back` |
| `Alt+]` | Navigate Forward in Tab History | `navigate_forward` |

### Tree Structure

| Shortcut | Action | Action ID |
|---|---|---|
| `Alt+p`, `Alt+h`, `Ctrl+1` | Switch to Parent Tab | `switch_parent_tab` |
| `Alt+c`, `Alt+l`, `Ctrl+4` | Switch to Child Tab | `switch_child_tab` |
| `Alt+k`, `Ctrl+2` | Switch to Previous Sibling Tab | `switch_prev_sibling_tab` |
| `Alt+j`, `Ctrl+3` | Switch to Next Sibling Tab | `switch_next_sibling_tab` |
| `Alt+Shift+k`, `Ctrl+Shift+ArrowUp`, `Alt+ArrowUp` | Move Tab Up | `move_tab_up` |
| `Alt+Shift+j`, `Ctrl+Shift+ArrowDown`, `Alt+ArrowDown` | Move Tab Down | `move_tab_down` |
| `Alt+Shift+l`, `Ctrl+]`, `Ctrl+ArrowRight`, `Alt+ArrowRight` | Indent Tab (Make Child) | `increase_indent` |
| `Alt+Shift+h`, `Ctrl+[`, `Ctrl+ArrowLeft`, `Alt+ArrowLeft` | Outdent Tab (Promote) | `decrease_indent` |
| `Ctrl+Alt+[` | Promote All Children | `promote_child_tabs` |
| `Ctrl+Alt+h`, `ArrowLeft` | Collapse Tree Branch | `collapse_active_tab` |
| `Ctrl+Alt+l`, `ArrowRight` | Expand Tree Branch | `expand_active_tab` |

### Search, Overlays & Appearance

| Shortcut | Action | Action ID |
|---|---|---|
| `Ctrl+b` | Toggle Sidebar | `toggle_sidebar` |
| `Ctrl+Shift+b` | Toggle Info Sidebar | `toggle_context_sidebar` |
| `Alt+Shift+b` | Toggle Minimap | `toggle_minimap` |
| `/`, `Ctrl+Shift+f` | Open In-Page Search Bar | `open_search` |
| `n` | Next Search Match | `find_next` |
| `N` | Previous Search Match | `find_prev` |
| `Ctrl+Shift+k` | Open Quick Switcher | `open_quick_switcher` |
| `Ctrl+Alt+f` | Search Across Open Tabs | `search_open_tabs` |
| `Ctrl+Shift+u`, `;` | Enter Hint Mode (`Shift` = external/secondary, `Ctrl` = background, `Alt` = copy URL) | `enter_hint_mode` |
| `Ctrl+Shift+d` | Bookmark / Unbookmark Active Tab | `toggle_bookmark` |
| `Ctrl+Alt+u` | Jump to Next Unread / Highlighted Tab | `next_unread_tab` |
| `Ctrl+Shift+a` | Open Archive Explorer | `open_archive` |
| `Ctrl+,` | Open Settings | `open_settings` |
| `F1`, `?` | Toggle Keybind Cheat Sheet | `toggle_keybind_help` |
| `Escape` | Close Overlay / Cancel | `close_overlay` |
| `Ctrl+=`, `Ctrl++` | Increase UI & Font Scale | `increase_ui_scale` |
| `Ctrl+-`, `Ctrl+_` | Decrease UI & Font Scale | `decrease_ui_scale` |
| `Ctrl+0` | Reset UI & Font Scale | `reset_ui_scale` |

---

## Stream & Reading (Shared Across All Plugins)

Shared across Imageboards (`chan`), X (`x`), Reddit (`reddit`), RSS (`rss`), Hacker News (`hn`), Forums (`forum`), Notes (`notes`), and Unified Feeds.

### Navigation & Scrolling

| Shortcut | Action | Action ID |
|---|---|---|
| `j` | Next Item | `stream_next` |
| `k` | Previous Item | `stream_prev` |
| `g`, `Home` | Jump to Top | `stream_top` |
| `G`, `End` | Jump to Bottom | `stream_bottom` |
| `t` | Align Focused Item to Top | `stream_align_top` |
| `b` | Align Focused Item to Bottom | `stream_align_bottom` |
| `ArrowUp` | Scroll View Up | `stream_scroll_up` |
| `ArrowDown` | Scroll View Down | `stream_scroll_down` |
| `Ctrl+u`, `PageUp` | Scroll Page Up | `stream_page_up` |
| `Ctrl+d`, `PageDown` | Scroll Page Down | `stream_page_down` |
| `Ctrl+o` | Jump Backward in Stream | `stream_jump_back` |
| `Ctrl+i` | Jump Forward in Stream | `stream_jump_forward` |
| `Enter`, `o` | Open Focused Item | `stream_activate` |
| `Alt+o` | Open Focused Item in Background | `stream_open_background` |
| `Ctrl+Alt+o` | Open Focused Item in Private Tab | `stream_open_private` |
| `Alt+Shift+o`, `Ctrl+Alt+Shift+o` | Open Focused Item in Private Tab (Background) | `stream_open_private_background` |
| `w` | Open in External Web Browser | `open_in_browser` |
| `V` | Toggle Catalog Grid View | `toggle_catalog` |
| `Alt+Shift+g` | Toggle Catalog Grid Navigation (`Linear` / `VimGrid`) | `toggle_catalog_navigation_mode` |

### Inline Nested Replies & Comment Trees

| Shortcut | Action | Action ID |
|---|---|---|
| `c` | Toggle Inline Replies | `toggle_post_nesting` |
| `C` | Toggle Root Inline Replies | `toggle_root_nesting` |
| `J`, `Shift+ArrowDown` | Next Inline Nested Reply | `navigate_next_nested` |
| `K`, `Shift+ArrowUp` | Previous Inline Nested Reply | `navigate_prev_nested` |
| `d` | Close Focused Nested Reply | `close_focused_nested_post` |
| `T` | Jump to Focused Nested Post | `jump_to_focused_nested_post` |
| `h` | Go to Parent Comment Level | `stream_nest_parent` |
| `l` | Go Deeper into Child Replies | `stream_nest_child` |
| `H` | Return to Root Comment | `stream_nest_root` |
| `L` | Expand Full Nested Reply Tree | `stream_nest_expand_subtree` |

### Media, Lightbox & Clipboard

| Shortcut | Action | Action ID |
|---|---|---|
| `e` | Expand Focused Media | `toggle_inline_expand` |
| `Alt+e` | Expand All Post Media | `toggle_post_attachments_expand` |
| `E` | Expand All Stream Media | `toggle_all_inline_expand` |
| `z` | Toggle 1:1 Media Zoom | `stream_zoom_media` |
| `Z` | Open Media Lightbox (`Escape`/`Z` closes) | `stream_open_lightbox` |
| `{` | Previous Media Attachment | `navigate_prev_attachment` |
| `}` | Next Media Attachment | `navigate_next_attachment` |
| `O` | Open Media in External Player / Viewer | `open_external_media` |
| `y` | Copy Focused Post Text | `copy_post_text` |
| `Y` | Copy Focused Media | `copy_post_media` |
| `Alt+y` | Copy Focused Post URL | `copy_post_url` |

### Filtering, Refresh, Selection, Screenshots & Archiving

| Shortcut | Action | Action ID |
|---|---|---|
| `r` | Refresh Stream | `refresh_stream` |
| `u` | Toggle Auto-Refresh | `toggle_auto_refresh` |
| `i` | Toggle Media-Only Filter | `toggle_media_only` |
| `Ctrl+f` | Focus Filter Input | `focus_filter_input` |
| `D`, `Delete` | Delete Focused Post | `delete_focused_post` |
| `Alt+s` | Mark / Unmark Focused Card | `toggle_stream_selection` |
| `Ctrl+Alt+s` | Clear Marked Cards | `clear_stream_selection` |
| `Alt+Shift+v` | Toggle Selected Cards Filter | `toggle_selected_only` |
| `P` | Screenshot Focused / Selected Card(s) | `screenshot_selected` |
| `Ctrl+Shift+p` | Screenshot Entire Stream | `screenshot_stream` |
| `Alt+Shift+p` | Save Screenshot As… | `screenshot_save_as` |
| `A` | Archive / Unarchive Current Thread | `toggle_archive_thread` |
| `Alt+Shift+a` | Archive Full Media for Current Thread | `archive_thread_full_media` |
| `S` | Quick-Save Focused Media | `save_focused_media` |
| `Alt+Shift+s` | Save Focused Media As… | `save_focused_media_as` |
| `Ctrl+e` | Open Archive / Cache Folder in File Manager | `open_file_explorer` |

### Composer (Shared Panel Actions)

| Shortcut | Action | Action ID |
|---|---|---|
| `a` | Open Composer / New Post | `open_composer` |
| `q` | Reply / Quote Focused Post | `reply_focused_post` |
| `Ctrl+Enter`, `Ctrl+s` | Submit Composer Draft | `submit_composer` |
| `Alt+v` | Paste Clipboard into Composer | `paste_composer_clipboard` |
| `Alt+a` | Attach File to Composer | `attach_composer_file` |

---

## Plugin-Specific Shortcuts

### Imageboards (`chan`)

| Shortcut | Action | Action ID |
|---|---|---|
| `Alt+n` | Jump to First Unread Post | `jump_to_new_posts` |
| `Alt+PageDown` | Next Board Index Page | `next_page` |
| `Alt+PageUp` | Previous Board Index Page | `prev_page` |
| `]` | Jump to Next `(You)` Post / Reply | `navigate_next_you_reply` |
| `[` | Jump to Previous `(You)` Post / Reply | `navigate_prev_you_reply` |
| `I` | Toggle Highlight on Focused Poster ID | `toggle_poster_id_highlight` |
| `Alt+Shift+i` | Filter Only Active / Focused Poster ID | `toggle_poster_id_filter` |
| `>` | Jump to Next Post by Active Poster ID | `navigate_next_poster_id` |
| `<` | Jump to Previous Post by Active Poster ID | `navigate_prev_poster_id` |
| `s` | Cycle Catalog Sort (`Bump → Date → Replies → Images`) | `cycle_catalog_sort` |
| `v` | Toggle Thread / Container Gallery Mode | `toggle_gallery` |
| `Space` | Launch / Toggle Video Playback | `toggle_video_playback` |
| `m` | Toggle Video Mute | `toggle_video_mute` |
| `Alt+r` | Toggle Spoiler Reveal on Focused Post | `toggle_post_spoilers` |
| `Alt+Shift+r` | Toggle Reveal All Spoilers in Tab | `toggle_all_spoilers` |
| `Q` | Toggle Quick Reply / New Thread Panel | `toggle_quick_reply` |
| `Alt+Shift+y` | Toggle `(You)` Ownership on Post | `toggle_post_you` |
| `R` | Refresh All Live Open Thread Tabs | `refresh_all_threads` |
| `B` | Scroll Focused Post Body to Bottom | `scroll_post_body_bottom` |
| `Ctrl+p` *(Quick Reply)* | Toggle Edit / Preview | `toggle_post_preview` |
| `Ctrl+r` *(Quick Reply)* | Load / Reload CAPTCHA | `load_captcha` |
| `Ctrl+k` *(Quick Reply)* | Cycle Editor ↔ CAPTCHA Focus | `toggle_captcha_focus` |
| `Alt+g` *(Quick Reply)* | Toggle `sage` | `qr_toggle_sage` |
| `Alt+u` *(Quick Reply)* | Toggle Spoiler Flag | `qr_toggle_spoiler` |
| `Alt+f` *(Quick Reply)* | Toggle Randomized Filename | `qr_toggle_randomize_filename` |
| `Alt+i` *(Quick Reply)* | Pin Quick Reply Open After Submit | `qr_toggle_pin` |
| `Alt+d` *(Quick Reply)* | Detach / Dock Quick Reply Window | `qr_toggle_detach` |

### X / Twitter (`x`)

| Shortcut | Action | Action ID |
|---|---|---|
| `Alt+u` | Open Focused Post's Author Profile (New Tab) | `open_focused_author` |
| `Alt+Shift+u` | Open Focused Post's Author Profile (Background Tab) | `open_focused_author_background` |
| `Alt+/` | Focus Live `"Search X…"` / `"Search @handle…"` Toolbar Input (`Search`, `Trends`, `Profile`) | `focus_x_search` |
| `Alt+Shift+q` | View Quotes of Focused Post (`quoted_tweet_id:<id>`) | `view_post_quotes` |
| `Alt+q` | Activate / Jump to Quoted Post | `activate_quoted_post` |
| `Alt+r` | Toggle Hide Reposts | `toggle_hide_reposts` |
| `B` | Toggle Hide Replies Before OP (Ad Filter) | `toggle_hide_before_op` |
| `v` | Toggle Nested vs. Flat Chronological Conversation | `toggle_thread_mode` |
| `m` | Load More Posts (Focal Thread / Timeline) | `load_more_focal` |
| `M` | Load More Replies (Focused Post) | `load_more_selected` |
| `[` | Previous Route Sub-Tab | `prev_subtab` |
| `]` | Next Route Sub-Tab | `next_subtab` |
| `Alt+Shift+t` | Open / Close 467-WOEID Trend Location Picker | `toggle_location_picker` |
| `Q` | Quote Focused Post | `quote_focused_post` |
| `f` | Like / Unlike Focused Post | `like_focused_post` |
| `s` | Bookmark / Unbookmark Focused Post | `bookmark_focused_post` |
| `R` | Repost / Quote Confirmation Bar | `repost_focused_post` |
| `p` | Pin / Archive Focused Individual Post | `toggle_pin_post` |
| `Alt+m` *(X Composer)* | Toggle 280-char vs. 25,000-char Long-Form | `toggle_composer_long_form` |
| `Alt+Shift+n` *(X Composer)* | Reset Reply/Quote Target to New Post | `reset_composer_to_new_post` |

### Reddit (`reddit`)

| Shortcut | Action | Action ID |
|---|---|---|
| `v` | Toggle Threaded vs. Flat Comments | `toggle_thread_mode` |
| `s` | Cycle Sort (`Hot`/`New`/`Top`/`Rising`, etc.) | `cycle_sort` |
| `p` | Cycle Time Range (`Hour`/`Day`/`Week`/`Month`/`Year`/`All`) | `cycle_time_range` |
| `[` | Previous User Profile Sub-Tab | `prev_subtab` |
| `]` | Next User Profile Sub-Tab | `next_subtab` |
| `m` | Load Next Listing Page | `load_more_listing` |
| `Alt+r` | Toggle Spoiler Reveal on Focused Post | `toggle_post_spoilers` |
| `Alt+Shift+r` | Toggle Reveal All Spoilers in Tab | `toggle_all_spoilers` |

### RSS (`rss`)

| Shortcut | Action | Action ID |
|---|---|---|
| `m` | Toggle Entry Read / Unread | `toggle_entry_read` |
| `U` | Toggle Unread-Only Filter | `toggle_unread_only` |
| `R` | Mark All Entries Read | `mark_all_read` |
| `s` | Subscribe / Unsubscribe Feed | `toggle_subscribe` |

### Hacker News (`hn`)

| Shortcut | Action | Action ID |
|---|---|---|
| `v` | Toggle Flat / Threaded Comments | `toggle_thread_mode` |
| `s` | Cycle Sort (`HN Order`/`Oldest`/`Newest` or `Relevance`/`Date`) | `cycle_sort` |
| `m` | Load Next 30 Stories | `load_more_listing` |
| `O` | Open Focused Story's External Article URL | `open_external_url` |

### Forums (`forum`)

| Shortcut | Action | Action ID |
|---|---|---|
| `]` | Next Page of Forum Listing / Thread | `forum_next_page` |
| `[` | Previous Page of Forum Thread | `forum_prev_page` |
| `gA` | Fetch & Archive All Remaining Pages of Thread | `forum_archive_all_pages` |
| `Alt+r` | Toggle Spoiler Reveal on Focused Post | `toggle_post_spoilers` |
| `Alt+Shift+r` | Toggle Reveal All Spoilers in Tab | `toggle_all_spoilers` |

### Notes (`notes`)

| Shortcut | Action | Action ID |
|---|---|---|
| `Alt+n` *(Quick Note)* | Toggle Scratchpad Panel | `toggle_scratchpad` |

---

## Built-In Surfaces

- **Archive Explorer (`scry://archive`):** Supports shared stream shortcuts plus `[` / `]` (cycle plugin), `{` / `}` (cycle site), `Alt+[` / `Alt+]` (cycle board/container), `s` (cycle sort), `v` (toggle Search Bodies), `Alt+r` (rescan archive).
- **Containers / Unified Feed:** Supports shared stream shortcuts plus `v` (cycle Container view mode) and `s` (toggle Newest/Oldest sort).
- **Media Lightbox:** `Escape` or `Z` closes; `Y` copies media; `Alt+y` copies URL; `S` / `Alt+Shift+s` saves media.
