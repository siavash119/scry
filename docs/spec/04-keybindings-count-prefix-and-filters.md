# 04 — Keybindings, CountPrefix & Filter Engines

## 1. Keybind Sequence Format & 4-Stage Scoped Resolution

### Sequence Syntax
A keybind sequence is a whitespace-separated list of chords (typically 1 chord, optionally multi-chord), formatted canonically as `[Ctrl+][Alt+][Shift+][Meta+]<Key>`:
- Named keys: `Enter`, `Escape`, `Tab`, `Space`, `Backspace`, `Delete`, `Home`, `End`, `PageUp`, `PageDown`, `ArrowUp`, `ArrowDown`, `ArrowLeft`, `ArrowRight`, `F1`..`F12`.
- Printable shifted characters: Uppercase letters (`G`, `J`, `K`, `P`, `S`, `A`, `Y`, `Z`, `X`, `O`, `D`, `E`, `C`, `T`, `N`) and shifted punctuation (`{`, `}`, `/`, `+`, `_`) match without requiring an explicit `Shift+` prefix unless combined with `Ctrl` or `Alt` (e.g., `Ctrl+Shift+p`, `Alt+Shift+a`).
- Every action may bind zero, one, or multiple sequences (`string[]`).

### `KeybindScope` & 4-Stage Dispatch Precedence
When a key press arrives, the runtime resolves it strictly in this order (first match wins):

1. **Stage 1 — Active Modal / Overlay Interception:**
   - If `QuickSwitcher`, `MediaLightbox`, or a Keybind Capture Row is open, it consumes keys first (`Escape` always dismisses).
2. **Stage 2 — Active `DockablePanel` Scope (`PanelKeybind` / `AnyPanel`):**
   - If a dockable panel is open and focused (or the binding is marked `allow_while_input_focused = true`), check panel-scoped bindings (e.g., `submit_composer` `Ctrl+Enter`/`Ctrl+s`, `paste_composer_clipboard` `Alt+v`, `attach_composer_file` `Alt+a`, `toggle_scratchpad` `Alt+n`).
3. **Stage 3 — `CountPrefix` Digit Accumulation (when no text input is focused):**
   - Digits `1`–`9` start or append to the pending numeric count; `0` appends to an already-started count (capped at 4 digits / `9999`).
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
- **Group 2 — Absolute Indexing:**
  - `[N]g` (`stream_top`) / `[N]G` (`stream_bottom`): Jump directly to 1-based stream item `#N` (clamped to `1..=len`). Without a prefix, `g` jumps to item `1` and `G` jumps to item `len`.
- **Group 3 — Attachment Indexing:**
  - `[N]e` (`toggle_inline_expand`), `[N]z` (`stream_zoom_media`), `[N]Z` (`stream_open_lightbox`): Target the 1-based `N`-th media attachment on the focused card (clamped to `1..=attachments.len()`).
  - `[N]}` / `[N]{`: Advance/retreat focused attachment by `N`.

---

## 3. All 42 `ShellCommand` Actions

| # | Action ID | Label | Category | Default Sequences |
|---|---|---|---|---|
| 1 | `select_next_tab` | Next Tab | Navigation & History | `Ctrl+Tab`, `Ctrl+PageDown` |
| 2 | `select_prev_tab` | Previous Tab | Navigation & History | `Ctrl+Shift+Tab`, `Ctrl+PageUp` |
| 3 | `switch_parent_tab` | Switch to Parent Tab | Tree Structure | `Alt+p`, `Alt+h`, `Ctrl+1` |
| 4 | `switch_child_tab` | Switch to Child Tab | Tree Structure | `Alt+c`, `Alt+l`, `Ctrl+4` |
| 5 | `switch_prev_sibling_tab` | Switch to Previous Sibling Tab | Tree Structure | `Alt+k`, `Ctrl+2` |
| 6 | `switch_next_sibling_tab` | Switch to Next Sibling Tab | Tree Structure | `Alt+j`, `Ctrl+3` |
| 7 | `new_tab` | New Tab | Tabs & Windows | `Ctrl+t` |
| 8 | `new_private_tab` | New Private Tab | Tabs & Windows | `Ctrl+Alt+t` |
| 9 | `new_window` | New Window | Tabs & Windows | `Ctrl+n` |
| 10 | `new_private_window` | New Private Window | Tabs & Windows | `Ctrl+Alt+n` |
| 11 | `new_container` | New Container Tab | Tabs & Windows | `Alt+t`, `Ctrl+Shift+g` |
| 12 | `close_active_tab` | Close Active Tab | Tabs & Windows | `Ctrl+w`, `x` |
| 13 | `close_child_tabs` | Close Child Tabs | Tabs & Windows | `X`, `Ctrl+Alt+w` |
| 14 | `close_subtree_dead_tabs` | Close 404'd Threads in Subtree | Tabs & Windows | `Alt+x` |
| 15 | `close_window_dead_tabs` | Close All 404'd Threads in Window | Tabs & Windows | *(unbound)* |
| 16 | `reopen_closed_tab` | Reopen Closed Tab | Navigation & History | `Ctrl+Shift+t` |
| 17 | `reopen_closed_window` | Reopen Closed Window | Navigation & History | `Ctrl+Shift+n` |
| 18 | `move_tab_to_new_window` | Move Tab Subtree to New Window | Tabs & Windows | `Ctrl+Shift+w`, `Alt+w` |
| 19 | `clear_closed_history` | Clear Closed Tabs & Windows History | Navigation & History | *(unbound)* |
| 20 | `toggle_sidebar` | Toggle Sidebar | Search & Appearance | `Ctrl+b` |
| 21 | `move_tab_up` | Move Tab Up | Tree Structure | `Alt+Shift+k`, `Ctrl+Shift+ArrowUp`, `Alt+ArrowUp` |
| 22 | `move_tab_down` | Move Tab Down | Tree Structure | `Alt+Shift+j`, `Ctrl+Shift+ArrowDown`, `Alt+ArrowDown` |
| 23 | `increase_indent` | Indent Tab (Make Child) | Tree Structure | `Alt+Shift+l`, `Ctrl+]`, `Ctrl+ArrowRight`, `Alt+ArrowRight` |
| 24 | `decrease_indent` | Outdent Tab (Promote) | Tree Structure | `Alt+Shift+h`, `Ctrl+[`, `Ctrl+ArrowLeft`, `Alt+ArrowLeft` |
| 25 | `collapse_active_tab` | Collapse Tree Branch | Tree Structure | `Ctrl+Alt+h`, `ArrowLeft` |
| 26 | `expand_active_tab` | Expand Tree Branch | Tree Structure | `Ctrl+Alt+l`, `ArrowRight` |
| 27 | `rename_active_tab` | Rename Active Tab | Tabs & Windows | `F2` |
| 28 | `focus_url_input` | Focus URL Input | Navigation & History | `Ctrl+l` |
| 29 | `navigate_back` | Navigate Back in Tab History | Navigation & History | `Alt+[` |
| 30 | `navigate_forward` | Navigate Forward in Tab History | Navigation & History | `Alt+]` |
| 31 | `open_search` | Open In-Page Search Bar | Search & Appearance | `/`, `Ctrl+Shift+f` |
| 32 | `find_next` | Next Search Match | Search & Appearance | `n` |
| 33 | `find_prev` | Previous Search Match | Search & Appearance | `N` |
| 34 | `increase_ui_scale` | Increase UI & Font Scale | Search & Appearance | `Ctrl+=`, `Ctrl++` |
| 35 | `decrease_ui_scale` | Decrease UI & Font Scale | Search & Appearance | `Ctrl+-`, `Ctrl+_` |
| 36 | `reset_ui_scale` | Reset UI & Font Scale | Search & Appearance | `Ctrl+0` |
| 37 | `open_settings` | Open Settings | Search & Appearance | `Ctrl+,` |
| 38 | `open_archive` | Open Archive Explorer | Search & Appearance | `Ctrl+Shift+a` |
| 39 | `open_quick_switcher` | Open Quick Switcher | Search & Appearance | `Ctrl+Shift+k` |
| 40 | `toggle_bookmark` | Bookmark / Unbookmark Active Tab | Search & Appearance | `Ctrl+Shift+d` |
| 41 | `next_unread_tab` | Jump to Next Unread / Highlighted Tab | Search & Appearance | `Ctrl+Alt+u` |
| 42 | `close_overlay` | Close Overlay / Cancel | Search & Appearance | `Escape` |

---

## 4. All 57 `SharedKeybind` Actions

Shared across all stream-capable plugins (`chan`, `x`, `reddit`, `rss`, `notes`, and `UnifiedFeed`):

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
| 14 | `toggle_sub_nesting` | Toggle Focused Sub-Replies | Tab | `C` |
| 15 | `navigate_next_nested` | Next Inline Nested Reply | Tab | `J`, `Shift+ArrowDown` |
| 16 | `navigate_prev_nested` | Previous Inline Nested Reply | Tab | `K`, `Shift+ArrowUp` |
| 17 | `close_focused_nested_post` | Close Focused Nested Reply | Tab | `d` |
| 18 | `jump_to_focused_nested_post` | Jump to Focused Nested Post | Tab | `T` |
| 19 | `stream_nest_parent` | Go to Parent Comment Level | Tab | `h` |
| 20 | `stream_nest_child` | Go Deeper into Child Replies | Tab | `l` |
| 21 | `stream_activate` | Open Focused Item | Tab | `Enter`, `o` |
| 22 | `stream_open_background` | Open Focused Item in Background | Tab | `Alt+o` |
| 23 | `stream_open_private` | Open Focused Item in Private Tab | Tab | `Ctrl+Alt+o` |
| 24 | `stream_open_private_background` | Open Focused Item in Private Tab (Background) | Tab | `Alt+Shift+o`, `Ctrl+Alt+Shift+o` |
| 25 | `toggle_inline_expand` | Expand Focused Media | Tab | `e` |
| 26 | `toggle_post_attachments_expand` | Expand All Post Media | Tab | `Alt+e` |
| 27 | `toggle_all_inline_expand` | Expand All Stream Media | Tab | `E` |
| 28 | `stream_zoom_media` | Toggle 1:1 Media Zoom | Tab | `z` |
| 29 | `stream_open_lightbox` | Open Media Lightbox | Tab | `Z` |
| 30 | `navigate_prev_attachment` | Previous Media Attachment | Tab | `{` |
| 31 | `navigate_next_attachment` | Next Media Attachment | Tab | `}` |
| 32 | `open_external_media` | Open Media in External Player / Viewer | Tab | `O` |
| 33 | `open_in_browser` | Open in External Web Browser | Tab | `w` |
| 34 | `refresh_stream` | Refresh Stream | Tab | `r` |
| 35 | `toggle_auto_refresh` | Toggle Auto-Refresh | Tab | `u` |
| 36 | `toggle_media_only` | Toggle Media-Only Filter | Tab | `i` |
| 37 | `copy_post_text` | Copy Focused Post Text | Tab | `y` |
| 38 | `copy_post_media` | Copy Focused Media | Tab | `Y` |
| 39 | `copy_post_url` | Copy Focused Post URL | Tab | `Alt+y` |
| 40 | `focus_filter_input` | Focus Filter Input | Tab (input-allowed) | `Ctrl+f` |
| 41 | `delete_focused_post` | Delete Focused Post | Tab | `D`, `Delete` |
| 42 | `toggle_stream_selection` | Mark / Unmark Focused Card | Tab (input-allowed) | `Alt+s` |
| 43 | `clear_stream_selection` | Clear Marked Cards | Tab (input-allowed) | `Ctrl+Alt+s` |
| 44 | `toggle_selected_only` | Toggle Selected Cards Filter | Tab (input-allowed) | `Alt+Shift+v` |
| 45 | `screenshot_selected` | Screenshot Focused / Selected Card(s) | Tab | `P` |
| 46 | `screenshot_stream` | Screenshot Entire Stream | Tab (input-allowed) | `Ctrl+Shift+p` |
| 47 | `screenshot_save_as` | Save Screenshot As… | Tab (input-allowed) | `Alt+Shift+p` |
| 48 | `open_composer` | Open Composer / New Post | Tab | `a` |
| 49 | `reply_focused_post` | Reply / Quote Focused Post | Tab | `q` |
| 50 | `submit_composer` | Submit Composer Draft | AnyPanel (input-allowed) | `Ctrl+Enter`, `Ctrl+s` |
| 51 | `paste_composer_clipboard` | Paste Clipboard into Composer | AnyPanel (input-allowed) | `Alt+v` |
| 52 | `attach_composer_file` | Attach File to Composer | AnyPanel (input-allowed) | `Alt+a` |
| 53 | `toggle_archive_thread` | Archive / Unarchive Current Thread | Tab | `A` |
| 54 | `archive_thread_full_media` | Archive Full Media for Current Thread | Tab | `Alt+Shift+a` |
| 55 | `save_focused_media` | Quick-Save Focused Media | Tab | `S` |
| 56 | `save_focused_media_as` | Save Focused Media As… | Tab | `Alt+Shift+s` |
| 57 | `open_file_explorer` | Open Archive / Cache Folder in File Manager | Tab | `Ctrl+e` |

### Notable Plugin-Specific Keybinds (Collision-Free with Shell & Shared)
- **`chan`:** `toggle_post_you` (`Alt+Shift+y`), `toggle_filter_you` (filter to `(You)` replies), `fetch_captcha` (inside `QuickReply`).
- **`x`:** `toggle_like`, `toggle_repost`, `toggle_bookmark_post`, `open_trends`.
- **`notes`:** `toggle_scratchpad` (`Alt+n`, panel `"quick_note"`, `allow_while_input_focused = true`).

---

## 5. `CompiledTextMatcher` & Filter Rule Engines

### `CompiledTextMatcher`
Used by in-page search (`/`), toolbar filters (`Ctrl+f`), `FeedFilterRule`, and `XFilterRule`:
- **Literal mode (default):** Case-insensitive substring match.
- **Regex mode:** Activated when the pattern is wrapped in `/pattern/flags` (supporting `i` case-insensitive, `m` multi-line, `s` dot-all).
- **Safety invariant:** Regex compilation **MUST** enforce a bounded NFA/DFA size limit and fall back safely to literal matching or mark the rule invalid — never panic or suffer catastrophic backtracking (ReDoS).

### 4chan X Compatible Filter Engine (`chan` plugin)
Parses 4chan X filter syntax line-by-line:
- Format: `/regex/flags;op:only|yes|no;boards:g,v;stub:yes|no;highlight:<class>;top:yes|no`
- Comments start with `#`.
- `stub:yes` (or `stub;`) replaces matched posts/threads with a collapsible one-line stub rather than hiding them completely; `stub:no` hides completely.
- `op:only` applies only to thread OPs (catalog/board view); `op:no` applies only to replies.
- `boards:` restricts to comma-separated board codes (supports `!board` negation).

### `FeedFilterRule` (`UnifiedFeed` & `x` / `reddit` / `rss`)
Each rule is `{ "pattern": string, "action": "hide" | "collapse_stub", "enabled": boolean }`:
- Evaluated in order against item author, title, and body text via `CompiledTextMatcher`.
- `"hide"` omits the card from the visible stream; `"collapse_stub"` renders a compact one-line expandable placeholder.
