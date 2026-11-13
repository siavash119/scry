# rschan — Agent Context & Engineering Specification (`AGENTS.md`)

`rschan` is a high-performance, panic-free desktop client and local archiver in Rust for 4chan and compatible imageboards. It features a hierarchical Tree Style Tab sidebar, offline-first local archiving with SQLite indexing, chronological multi-thread container merging, selective on-demand media downloading, full Vim keyboard navigation, and 4chan X filter compatibility.

---

## 1. Companion Specification Documents (`docs/`)

The project's complete, framework-agnostic specifications are modularized in `docs/` so that any LLM agent can understand, maintain, or **rebuild the entire application from scratch in any GUI framework** (e.g., Iced, egui, gpui, Slint, GTK4, Qt, Dioxus):

- **[`docs/ARCHITECTURE_AND_DATA_MODELS.md`](docs/ARCHITECTURE_AND_DATA_MODELS.md):** Pure-Rust domain layer (`model/`), multi-site endpoint routing (`ChanSite`), JSON schemas (`Post`, `Thread`, `CatalogThread`), HTML sanitization & tokenization, local archive folder layout, SQLite `archive.db` schema, `TabTree` algorithms, and CLI commands (`download`, `screenshot`, `rescan`, `rebuild-db`).
- **[`docs/UI_AND_VIEW_SPECIFICATIONS.md`](docs/UI_AND_VIEW_SPECIFICATIONS.md):** Framework-independent UI layout, 19-token `AppPalette` (Dark, Light, Custom), unified `Toolbar` button system, Tree Style Tab Sidebar, Board Index, Catalog Grid, Thread View (All / Images Only / Gallery), Merged Container View, Local Archive Explorer, and Settings Modal.
- **[`docs/KEYBINDINGS_AND_FILTERS.md`](docs/KEYBINDINGS_AND_FILTERS.md):** Complete registry of all 62 `AppCommand` actions, default Vim chords, `KeybindChord` parser, Jump List (`Ctrl+o`/`Ctrl+i`), recursive reply nesting (`c`/`C`, `J`/`K`), and the 14-field 4chan X regex/string filter engine.
- **[`docs/REBUILD_PLAN_AND_MILESTONES.md`](docs/REBUILD_PLAN_AND_MILESTONES.md):** Step-by-step milestone blueprint and verification checklist for building or porting `rschan` in any GUI library.

---

## 2. Non-Negotiable Engineering Rules

1. **Zero-Panic Stability:**
   - The application must never crash or panic on any user input, malformed JSON, network failure, or corrupt file.
   - Always check UTF-8 character boundaries (`is_char_boundary`) before slicing strings and use saturating/checked arithmetic for layout and scroll calculations.
2. **Strict Separation of Domain & GUI:**
   - `src/model/` and `src/cli.rs` must remain 100% independent of the GUI toolkit so the presentation layer (`src/gui/`) can be swapped without touching domain logic.
3. **Exact Layout & Styling Calculations:**
   - Never guess or hardcode estimated post heights, line counts, or text widths. Compute exact dimensions from layout bounds, media aspect ratios, and `AppPalette` tokens.
4. **Offline-First & Non-Destructive Archiving:**
   - Every viewed thread and board is archived locally under `{storage_dir}/{board}/{YYYY-MM}/{thread_no}/`.
   - Load cached JSON from disk first, then issue conditional HTTP requests (`If-Modified-Since` / `304 Not Modified`).
   - Merging remote thread updates into local `thread.json` must preserve remotely deleted ("ghost") posts with `deleted = Some(1)`.
5. **Asynchronous Non-Blocking I/O:**
   - Keep the UI thread responsive at 60 FPS. All HTTP requests, SQLite scans, and media downloads run in background tasks.
   - Download lightweight thumbnails (`{tim}s.jpg`) automatically; download full-size original media (`{tim}{ext}`) only on user expansion or CLI `download`.
6. **Scroll & Tree State Preservation:**
   - Never reset scroll offsets or collapse tab tree branches on background updates or tab switches.
   - Enable native middle-click autoscrolling (`.auto_scroll(true)`) across all content scrollables.
7. **100% Keyboard-Only (Mouseless) Operation:**
   - Every user-facing workflow, view transition, modal, and action must be completable via keyboard alone without requiring mouse hover, drag, or click.
   - Never embed hardcoded keybind/shortcut reminders in button labels or UI text, as all `AppCommand` keybindings are user-configurable in `SettingsModal`.
8. **Test Isolation & Mandatory Verification:**
   - Running `cargo test` must **never** modify the user's live `settings.json` or `tab_tree_session.json`.
   - Always run `cargo check --all-targets` and `cargo test` before completing any task, ensuring zero warnings and 100% passing tests.
9. **Progress Reports:**
   - Document major architectural additions and bug fixes in `progress_reports/{YYYYMMDD}-{title}.md`.

---

## 3. Repository Directory Structure

```
rschan/
├── AGENTS.md                         # Primary agent rules & architectural entry point
├── docs/                             # Complete framework-agnostic specifications
│   ├── ARCHITECTURE_AND_DATA_MODELS.md
│   ├── UI_AND_VIEW_SPECIFICATIONS.md
│   ├── KEYBINDINGS_AND_FILTERS.md
│   └── REBUILD_PLAN_AND_MILESTONES.md
├── src/
│   ├── main.rs                       # Entrypoint (routes CLI args or launches GUI)
│   ├── lib.rs                        # Library exports
│   ├── cli.rs                        # Headless CLI (download, screenshot, rescan, rebuild-db)
│   ├── model/                        # Pure domain layer (zero GUI dependencies)
│   │   ├── api/                      # 4chan/multi-site HTTP client, posting/captcha/auth, TransportBackend seam, parsers, HTML tokenizer
│   │   ├── archive_store.rs          # Canonical local archive filesystem & SQLite coordinator (ArchiveStore)
│   │   ├── cookie_store.rs           # Persistent cookie store (cookies.json, 4chan Pass & Set-Cookie ingestion)
│   │   ├── db.rs                     # SQLite archive database (rusqlite, WAL mode, threads & user_posts tables)
│   │   ├── session.rs                # Framework-independent per-tab session state & transitions (TabSession<C>, PostDraft)
│   │   ├── command.rs                # 62 AppCommands & configurable KeybindChord engine
│   │   ├── filter.rs                 # 4chan X regex & string post filtering engine
│   │   ├── settings.rs               # AppSettings, CustomColors (19 tokens), persistence
│   │   └── tab.rs                    # Hierarchical TabTree, drag-drop, session storage
│   └── gui/                          # Presentation layer (replaceable with any GUI library)
│       ├── theme.rs                  # AppPalette (DARK_PALETTE, LIGHT_PALETTE)
│       ├── media.rs                  # Proportional thumbnail & expanded image sizing
│       ├── gif.rs                    # Animated GIF frame decoder & timing cache
│       ├── video.rs                  # Native OS video player launcher
│       ├── operation.rs              # Viewport & card bounds querying
│       ├── screenshot.rs             # Offscreen CPU (tiny-skia) PNG screenshot renderer for Thread, Container & CLI
│       ├── app/                      # Root application state, tasks, view, update dispatch
│       │   └── update/post_stream.rs # Unified PostStreamMessage handler for Thread & Container views
│       └── components/               # Modular UI views & widgets (ViewContext & PostStreamMessage)
│           ├── toolbar.rs            # Unified Toolbar builder & button styles
│           ├── sidebar.rs            # Tree Style Tab sidebar
│           ├── board_view.rs         # Board index stream + preview replies
│           ├── catalog_view.rs       # Wrapping catalog grid + 4 sort modes
│           ├── thread_view.rs        # Thread stream, Images Only, Gallery mode
│           ├── container_merged_view.rs # Chronological multi-thread merged container view
│           ├── archive_view.rs       # Local SQLite archive explorer
│           ├── post_card.rs          # Post card header, flags, media, comments
│           ├── gallery_card.rs       # Gallery grid card
│           ├── nested_replies.rs     # Infinite recursive inline quote/reply nesting
│           ├── rich_comment.rs       # Selectable comment editor, syntax highlighter & clickable backlinks
│           ├── page_layout.rs        # Standard page wrapper (Toolbar + Scrollable)
│           ├── quick_reply.rs        # Floating & detachable OS window Quick Reply / New Thread composer
│           ├── search_bar.rs         # Bottom floating regex search bar
│           └── settings_modal.rs     # Self-contained SettingsModal, SettingsModalState & SettingsMessage
├── tests/                            # Unit & integration tests + real JSON fixtures
└── progress_reports/                 # Technical progress reports
```

---

## 4. Core Subsystems Quick Reference

- **Unified Top Toolbar (`components::toolbar`):**
  - Every view uses `Toolbar::new(palette)` with standardized button helpers (`toolbar_button`, `toolbar_toggle_button`, `toolbar_refresh_button`) and styles (`toolbar_button_style`, `toolbar_toggle_button_style`, `toolbar_disabled_button_style`), `[4, 8]` padding, and `12px` font size.
- **Tree Style Tab Sidebar (`model::tab`, `components::sidebar`):**
  - Unlimited parent-child depth (`12px` per level), container folders (`📁`), drag-and-drop with cycle prevention, inline rename (`F2`), middle-click close, unread badges (`+N` on threads, `[N]` on collapsed containers), and 3-cycle duplicate tab blink animation.
- **Thread & Merged Container Views (`thread_view`, `container_merged_view`):**
  - Precomputed O(1) reply backlink map (`HashMap<u64, Vec<u64>>`), selectable read-only comment text (`SelectCommentEditor` + `ChanHighlighter`) with hit-tested clickable quotes/URLs and full Vim keybinding pass-through, infinite recursive inline quote nesting (`>>123456` left-click or `c`/`C`), right-click jump with Jump List history (`Ctrl+o`/`Ctrl+i`), wide-image text pushdown (`> 55%` card width), and 3 view modes (`All Posts`, `📷 Images`, `🖼 Gallery`).
- **Vim Keybinding Defaults (`model::command`):**
  - Navigation: `j`/`k` (next/prev post), `J`/`K` (next/prev nested reply), `g`/`G` (top/bottom), `t`/`b` (align selected top/bottom), `Ctrl+d`/`Ctrl+u` (page down/up), `Ctrl+o`/`Ctrl+i` (jump back/forward), `H`/`L` (prev/next board page), `]`/`[` (next/prev `(You)` reply).
  - Actions: `o`/`Enter` (open/expand), `Alt+o` (open in background), `e`/`E` (expand inline/all), `O` (open external/visit root), `y` (copy post text), `p` (copy post original media), `q` (quote selected post), `Q`/`a` (toggle quick reply), `Ctrl+Enter`/`Ctrl+s` (submit post), `D`/`Delete` (delete selected post or archived thread), `Y` (toggle `(You)` on selected post), `Alt+s` or `s` in Thread/Container (toggle post selection for screenshot), `S` (screenshot selected/focused post), `Ctrl+Shift+s` (screenshot entire thread/container), `c`/`C` (nest root/sub replies), `i` (images only), `v` (gallery), `V` (toggle board index / catalog), `s` (cycle catalog sort), `r` (refresh active view), `R` (refresh all threads), `u` (per-thread auto-update).
  - Tabs & Overlays: `Ctrl+Tab`/`Ctrl+PageDown` and `Ctrl+Shift+Tab`/`Ctrl+PageUp` (next/prev tab), `Ctrl+t` (new tab), `Ctrl+Shift+t` (new container), `Ctrl+w`/`x` (close), `Ctrl+b` (sidebar), `h`/`l` (collapse/expand tab branch), `Alt+h`/`Alt+j`/`Alt+k`/`Alt+l` (tree nav), `Alt+H`/`Alt+J`/`Alt+K`/`Alt+L` or `Ctrl+[`/`Ctrl+]` (tree outdent/move down/move up/indent), `/` (search), `n`/`N` (next/prev match), `f`/`Ctrl+f` (filter input), `Ctrl+l` (URL bar), `Ctrl+,` (settings), `Escape` (close overlay).

---

## 5. Build, CLI & Verification Commands

```bash
# Typecheck all targets (library, binary, and integration tests)
cargo check --all-targets

# Run the complete unit and UI integration test suite
cargo test

# Headless CLI commands
cargo run -- download https://boards.4chan.org/g/thread/110203754
cargo run -- screenshot /g/110203754 --posts 110203754 --mode all --width 960
cargo run -- rescan
cargo run -- rebuild-db
```

---

## 6. External References

- **4chan API Documentation:** https://github.com/4chan/4chan-API
- **4chan Endpoints Specification:** https://github.com/4chan/4chan-API/blob/master/pages/Endpoints.md
- **4chan X Userscript Reference:** https://github.com/ccd0/4chan-x
- **Iced GUI Documentation:** https://docs.iced.rs/iced/

---

## Agent skills

### Issue tracker

Local markdown files under `.scratch/<feature-slug>/`. See `docs/agents/issue-tracker.md`.

### Triage labels

Default five canonical triage roles (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context (`GLOSSARY.md` and `docs/adr/` at the repo root). See `docs/agents/domain.md`.

