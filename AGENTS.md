# rschan — Agent Context (`AGENTS.md`)

`rschan` is an offline-first desktop imageboard client and local SQLite archiver in Rust (`iced` `0.15-dev` GUI + headless CLI) featuring a Tree Style Tab sidebar, recursive inline reply nesting, Vim navigation, offscreen PNG screenshots, and 4chan X filters.

---

## 1. Context Pointers

Read the target document when your task matches its trigger:

- **Reviewing or writing production/test code:** Read [`CODING_STANDARDS.md`](CODING_STANDARDS.md) for zero-panic rules, `src/model/` vs `src/gui/` boundaries, `ChanSite`/`ArchiveStore` routing invariants, screenshot fidelity, and `TestSandbox` isolation.
- **Naming domain concepts or recording architectural trade-offs:** Read [`GLOSSARY.md`](GLOSSARY.md), [`docs/adr/`](docs/adr/), and [`docs/agents/domain.md`](docs/agents/domain.md).
- **Modifying `src/model/`, `src/cli.rs`, SQLite `archive.db`, `ArchiveStore`, `TabTree`, or API endpoints:** Read [`docs/ARCHITECTURE_AND_DATA_MODELS.md`](docs/ARCHITECTURE_AND_DATA_MODELS.md).
- **Modifying `src/gui/` views, `AppPalette` themes, `SettingsModal`, `QuickReplyPanel`, offscreen screenshots, or `iced` `0.15-dev` widgets (`.boxed()`, `text_input`, `Headless`):** Read [`docs/UI_AND_VIEW_SPECIFICATIONS.md`](docs/UI_AND_VIEW_SPECIFICATIONS.md) (especially Section 7 for `iced` `0.15-dev` widget conventions).
- **Modifying `AppCommand`, keyboard navigation, Jump List, reply nesting (`c`/`C`, `J`/`K`), or 4chan X filters:** Read [`docs/KEYBINDINGS_AND_FILTERS.md`](docs/KEYBINDINGS_AND_FILTERS.md).
- **Tracking or triaging local issues under `.scratch/`:** Read [`docs/agents/issue-tracker.md`](docs/agents/issue-tracker.md) and [`docs/agents/triage-labels.md`](docs/agents/triage-labels.md).

---

## 2. Build, Verification & CLI Commands

Run all commands from the repository root (the pre-commit hook runs both `clippy` and `cargo test`):

```bash
# Mandatory verification before completing any code task (0 warnings, 100% passing tests)
cargo clippy --all-targets -- -D warnings && cargo test

# Headless CLI commands
cargo run -- download https://boards.4chan.org/g/thread/110203754
cargo run -- screenshot /g/110203754 --posts 110203754 --mode all --width 960
cargo run -- rescan
cargo run -- rebuild-db
```

---

## 3. External References

- **4chan API:** https://github.com/4chan/4chan-API
- **4chan X Userscript:** https://github.com/ccd0/4chan-x
- **Kuroba-Experimental:** https://github.com/K1rakishou/Kuroba-Experimental
