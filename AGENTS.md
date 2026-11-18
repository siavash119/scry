# bough & rschan — Agent Context (`AGENTS.md`)

6-crate Cargo workspace built around **`bough`** (`crates/bough-core` toolkit-free Tree Style Tab shell domain + `WindowWorkspace<W, R>` + `PluginTabStore<S>` + `VirtualStream<SubKey>` / `CardWidthMode` / `ImageScalingMode` + `CompiledSequenceMap<A>` + `DockablePanelPrefs` + `SettingsBundle`, `crates/bough-iced` `iced` `0.15-dev` unified `BrowserShell` (`BrowserShell::run`) + `ShellWorkspace` + `SettingsController` + `ShellProfile` + `ViewPlugin` + `ViewRouter` + `PluginTopology` + `VirtualStreamController` / `KeyedVirtualColumn` / `MeasuredLayoutCache` + `UniversalCard` + `CollapsibleContainer` + `selectable_text` + `DockablePanel` + `settings_form` + `media` + `scroll_ops` + standalone `SettingsWindow` / `bough://settings` `SettingsTab` + Unix socket IPC, `crates/bough-plugin-notes` reference starter plugin, `crates/bough-plugin-chan` offline-first imageboard & SQLite archiver plugin, and `crates/bough` multi-plugin shell binary) plus **`rschan`** (root standalone binary & re-export crate locked to `ChanPlugin` via `ShellProfile::standalone("rschan", "rschan")`).

---

## 1. Context Pointers

Read the target document when your task matches its trigger:

- **Writing or reviewing production/test code:** Read [`CODING_STANDARDS.md`](CODING_STANDARDS.md) for zero-panic rules, `bough-core` & `bough-plugin-chan::{model,cli}` vs `bough-iced` & `bough-plugin-chan::gui` boundaries, `ChanSite`/`ArchiveStore` routing invariants, screenshot fidelity, and `ShellProfile::sandboxed`/`TestSandbox` isolation.
- **Naming domain concepts or recording architectural trade-offs:** Read [`GLOSSARY-MAP.md`](GLOSSARY-MAP.md), [`crates/bough-core/GLOSSARY.md`](crates/bough-core/GLOSSARY.md), [`GLOSSARY.md`](GLOSSARY.md), [`docs/adr/`](docs/adr/), and [`docs/agents/domain.md`](docs/agents/domain.md).
- **Modifying `crates/bough-core/`, `crates/bough-plugin-chan/src/{model,cli.rs}`, `crates/bough/`, `src/`, `ShellProfile`, `PluginContext`, `WindowWorkspace<W, R>`, `PluginTabStore<S>`, `VirtualStream<SubKey>`, `ArchiveStore`, `ChanClient`, `TabTree<R>`, `RouteHistory<R>`, IPC, or API endpoints:** Read [`docs/ARCHITECTURE_AND_DATA_MODELS.md`](docs/ARCHITECTURE_AND_DATA_MODELS.md).
- **Modifying `crates/bough-iced/`, `crates/bough-plugin-notes/`, `crates/bough-plugin-chan/src/gui/`, `ThemePreset`/`PluginThemeOverride`, `BrowserShell`/`ViewRouter`/`WindowWorkspace`, `Sidebar`, `bough://settings`/`settings_form`, `VirtualStreamController`/`UniversalCard`/`CardWidthMode`/`ImageScalingMode`, `ContainerViewMode`/`FeedItem`/`UnifiedFeed`, `DockablePanel`/`QuickReplyPanel`, `media`/`selectable_text`/`collapsible`/`scroll_ops`, offscreen screenshots, or `iced` `0.15-dev` widgets:** Read [`docs/UI_AND_VIEW_SPECIFICATIONS.md`](docs/UI_AND_VIEW_SPECIFICATIONS.md) (especially Section 7 for `iced` `0.15-dev` widget conventions).
- **Modifying `ShellCommand`, `AppCommand`, `default_stream_keybind_specs()`, `KeybindSequence`/`PluginKeybindSpec`, `RouteHistory` Back/Forward (`Alt+[`/`Alt+]`), Jump List, reply nesting (`c`/`C`, `J`/`K`), `1:1` media zoom (`z`), or 4chan X filters:** Read [`docs/KEYBINDINGS_AND_FILTERS.md`](docs/KEYBINDINGS_AND_FILTERS.md).
- **Tracking or triaging local issues under `.scratch/`:** Read [`docs/agents/issue-tracker.md`](docs/agents/issue-tracker.md) and [`docs/agents/triage-labels.md`](docs/agents/triage-labels.md).

---

## 2. Build, Verification & CLI Commands

Run all commands from the repository root (the pre-commit hook runs both `clippy` and `cargo test` across the workspace):

```bash
# Mandatory verification before completing any code task (0 warnings, 100% passing tests)
cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace

# Feature-gated multi-plugin bough shell builds & standalone example
cargo check -p bough --no-default-features --features notes
cargo check -p bough --no-default-features --features chan
cargo run -p bough
cargo run -p bough-iced --example multi_view

# Multi-plugin bough CLI (`bough <plugin_id> <subcommand>`) & GUI/IPC URL open
cargo run -p bough -- chan download https://boards.4chan.org/g/thread/110203754
cargo run -p bough -- https://boards.4chan.org/g/ note:welcome

# Standalone rschan CLI (`rschan <subcommand>`) & GUI/IPC URL open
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
