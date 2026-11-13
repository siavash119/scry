# rschan — Agent Context & Engineering Specification (`AGENTS.md`)

`rschan` is a high-performance, panic-free desktop client and local archiver in Rust for 4chan and compatible imageboards. It features a hierarchical Tree Style Tab sidebar, offline-first local archiving with SQLite indexing, chronological multi-thread container merging, selective on-demand media downloading, full Vim keyboard navigation, offscreen PNG screenshot rendering, and 4chan X filter compatibility.

---

## 1. Companion Specification & Standards Documents

- **[`CODING_STANDARDS.md`](CODING_STANDARDS.md):** Architectural invariants, domain/GUI separation, `ChanSite`/`ArchiveStore` routing rules, layout & screenshot fidelity rules, and test isolation standards.
- **[`GLOSSARY.md`](GLOSSARY.md) & [`docs/adr/`](docs/adr/):** Ubiquitous domain language and Architecture Decision Records.
- **[`docs/ARCHITECTURE_AND_DATA_MODELS.md`](docs/ARCHITECTURE_AND_DATA_MODELS.md):** Pure-Rust domain layer (`src/model/`), multi-site endpoint routing (`ChanSite`), JSON schemas (`Post`, `Thread`, `CatalogThread`), HTML sanitization & tokenization, `ArchiveStore` folder layout, SQLite `archive.db` schema, `TabTree` algorithms, and CLI commands (`download`, `screenshot`, `rescan`, `rebuild-db`).
- **[`docs/UI_AND_VIEW_SPECIFICATIONS.md`](docs/UI_AND_VIEW_SPECIFICATIONS.md):** Framework-independent UI layout, 19-token `AppPalette` (`Dark`, `Light`, `Custom`), unified `Toolbar` button system, Tree Style Tab Sidebar, Board Index, Catalog Grid, Thread View (`All`, `ImagesOnly`, `Gallery`), Merged Container View, Local Archive Explorer, Settings Modal, and `iced` offscreen rendering conventions.
- **[`docs/KEYBINDINGS_AND_FILTERS.md`](docs/KEYBINDINGS_AND_FILTERS.md):** Complete registry of `AppCommand` actions, default Vim chords, `KeybindChord` parser, Jump List (`Ctrl+o`/`Ctrl+i`), recursive reply nesting (`c`/`C`, `J`/`K`), and the 14-field 4chan X regex/string filter engine.
- **[`docs/REBUILD_PLAN_AND_MILESTONES.md`](docs/REBUILD_PLAN_AND_MILESTONES.md):** Step-by-step milestone blueprint and verification checklist.

---

## 2. Non-Negotiable Engineering Rules

1. **Zero-Panic Stability:**
   - Never crash or panic on user input, malformed JSON, network failure, or corrupt files.
   - Always check UTF-8 character boundaries (`is_char_boundary`) before slicing strings and use saturating/checked arithmetic for layout and scroll calculations.
2. **Strict Separation of Domain & GUI:**
   - `src/model/` and `src/cli.rs` must remain 100% independent of `src/gui/` and `iced` (enforced by `architecture_tests` in `src/lib.rs`).
3. **Canonical URL & Path Routing:**
   - Construct remote URLs exclusively via `ChanSite` (`src/model/api/endpoint.rs`) and local archive paths via `ArchiveStore` (`src/model/archive_store.rs`).
4. **Exact Layout, Styling & Screenshot Fidelity:**
   - Compute exact dimensions from layout bounds, media aspect ratios, and `AppPalette` tokens (`app.active_palette` / `settings.resolve_palette()`).
   - Suppress transient focus borders (`for_screenshot: true`) when rendering offscreen post/thread screenshots.
5. **Offline-First & Non-Destructive Archiving:**
   - Every viewed thread and board is archived locally under `{storage_dir}/{board}/{YYYY-MM}/{thread_no}/`.
   - Load cached JSON from disk first, then issue conditional HTTP requests (`If-Modified-Since` / `304 Not Modified`).
   - Preserve remotely deleted ("ghost") posts with `deleted = Some(1)` when merging remote updates into local `thread.json`.
6. **Asynchronous Non-Blocking I/O:**
   - Run all HTTP requests, SQLite scans, and media downloads in background tasks. Download lightweight thumbnails (`{tim}s.jpg`) automatically; download original media (`{tim}{ext}`) only on user expansion or CLI `download`/`screenshot --expand-images`.
7. **Scroll, Tree State & Mouseless Operation:**
   - Never reset scroll offsets or collapse tab tree branches on background updates or tab switches. Enable `.auto_scroll(true)` on content scrollables.
   - Every workflow, view transition, modal, and action must be completable via keyboard alone. Never embed hardcoded keybind reminders in button labels or UI text.
8. **Test Isolation & Mandatory Verification:**
   - Running `cargo test` must **never** modify the user's live `settings.json` or `tab_tree_session.json`.
   - Always run `cargo clippy --all-targets -- -D warnings` and `cargo test` before completing any task, ensuring zero warnings and 100% passing tests.
9. **Progress Reports:**
   - Document major architectural additions and bug fixes in `progress_reports/{YYYYMMDD}-{title}.md`.

---

## 3. Build, CLI & Verification Commands

```bash
# Lint all targets (library, binary, and integration tests) with warnings denied
cargo clippy --all-targets -- -D warnings

# Run the complete unit, architectural, and UI integration test suite
cargo test

# Headless CLI commands
cargo run -- download https://boards.4chan.org/g/thread/110203754
cargo run -- screenshot /g/110203754 --posts 110203754 --mode all --width 960
cargo run -- rescan
cargo run -- rebuild-db
```

---

## 4. External References

- **4chan API Documentation:** https://github.com/4chan/4chan-API
- **4chan X Userscript Reference:** https://github.com/ccd0/4chan-x
- **Kuroba-Experimental Reference:** https://github.com/K1rakishou/Kuroba-Experimental
- **Iced GUI Documentation:** https://docs.iced.rs/iced/

---

## 5. Agent Skills

- **Issue tracker:** Local markdown files under `.scratch/<feature-slug>/`. See `docs/agents/issue-tracker.md`.
- **Triage labels:** Five canonical triage roles (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.
- **Domain docs:** Single-context (`GLOSSARY.md` and `docs/adr/` at the repo root). See `docs/agents/domain.md`.
