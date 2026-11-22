# bough & rschan — Agent Context (`AGENTS.md`)

8-crate Cargo workspace built around **`bough`** (`crates/bough-core` pure `serde`+`serde_json` Tree Style Tab shell domain + `WindowWorkspace<W, R>` + `PluginTabStore<S>` + `VirtualStream<SubKey>` + `UniversalCardSpec` / `TextMeasurer` / `CardWidthMode` / `ImageScalingMode` + `CompiledSequenceMap<A>` + `DockablePanelPrefs` + `SettingsBundle`, `crates/bough-runtime` toolkit-free runtime owning `ShellProfile` + `PluginContext` + toolkit-namespaced Unix socket IPC (`<app>-<toolkit>.sock`, `--toolkit iced|egui`, & `--no-ipc`) + `ShellWorkspace` + `SettingsController` + `MediaStore` + `ExternalMediaPlayer` + `PluginCore` + `RuntimeRouter` + declarative `SettingsSectionSpec<M>` + semantic `ScrollIntent` / `FocusCycleIntent` / `ClipboardPayload`, `crates/bough-iced` `iced` `0.15-dev` unified `BrowserShell` (`BrowserShell::run`) + `PluginView<C>` / `ViewPlugin<C, V>` + `ViewRouter` + `MediaCache` + `VirtualStreamController` / `KeyedVirtualColumn` / `MeasuredLayoutCache` + `UniversalCard` + `CollapsibleContainer` + `selectable_text` + `DockablePanel` + `settings_form` + `scroll_ops` + standalone `SettingsWindow` / `bough://settings` `SettingsTab`, `crates/bough-egui` `eframe` / `egui` `0.37` + `egui_virtual_list` `0.13` immediate-mode `BrowserShell` (`BrowserShell::run`, `wgpu` default + optional `glow`) + `PluginView<C>` / `ViewRouter` + trilinear-mipmapped `CardMedia` & `PrivateMediaBytesLoader` + `EguiVirtualStreamState` / `MiddleClickAutoScroll` + `UniversalCard` + `settings_view` + headless `egui-wgpu` offscreen `PostScreenshot`, `crates/bough-plugin-notes` feature-gated `NotesCore` + `NotesIcedView` / `NotesEguiView` starter plugin, `crates/bough-plugin-chan` offline-first imageboard & SQLite archiver feature-gated `ChanCore` + `ChanIcedView` / `ChanEguiView` plugin, and `crates/bough` multi-plugin shell binary) plus **`rschan`** (root standalone binary & re-export crate locked to `ChanPlugin` via `ShellProfile::standalone("rschan", "rschan")`).

---

## 1. Context Pointers

Read the target document when your task matches its trigger:

- **Writing or reviewing production/test code:** Read [`CODING_STANDARDS.md`](CODING_STANDARDS.md) for zero-panic rules, `bough-core` → `bough-runtime` → `bough-{iced,egui}` & feature-gated `PluginCore` vs `PluginView` cross-toolkit zero-contamination boundaries, `ChanSite`/`ArchiveStore` routing invariants, screenshot fidelity, and `ShellProfile::sandboxed`/`TestSandbox` isolation.
- **Naming domain concepts or recording architectural trade-offs:** Read [`GLOSSARY-MAP.md`](GLOSSARY-MAP.md), [`crates/bough-core/GLOSSARY.md`](crates/bough-core/GLOSSARY.md), [`GLOSSARY.md`](GLOSSARY.md), [`docs/adr/`](docs/adr/), and [`docs/agents/domain.md`](docs/agents/domain.md).
- **Modifying `crates/bough-core/`, `crates/bough-runtime/`, `crates/bough-plugin-chan/src/{model,core,cli.rs}`, `crates/bough/`, `src/`, `ShellProfile`, `PluginContext`, `PluginCore`, `RuntimeRouter`, `MediaStore`, `WindowWorkspace<W, R>`, `PluginTabStore<S>`, `VirtualStream<SubKey>`, `ArchiveStore`, `ChanClient`, `TabTree<R>`, `RouteHistory<R>`, IPC, `--toolkit`, or API endpoints:** Read [`docs/ARCHITECTURE_AND_DATA_MODELS.md`](docs/ARCHITECTURE_AND_DATA_MODELS.md).
- **Modifying `crates/bough-iced/`, `crates/bough-egui/`, `crates/bough-plugin-notes/`, `crates/bough-plugin-chan/src/{gui,egui_view}/`, `PluginView<C>`, `SettingsSectionSpec<M>`, `ThemePreset`/`PluginThemeOverride`, `BrowserShell`/`ViewRouter`/`WindowWorkspace`, `Sidebar`, `bough://settings`/`settings_form`/`settings_view`, `VirtualStreamController`/`EguiVirtualStreamState`/`UniversalCard`/`UniversalCardSpec`/`CardWidthMode`/`ImageScalingMode`, `ContainerViewMode`/`FeedItem`/`UnifiedFeed`, `DockablePanel`/`QuickReplyPanel`, `media`/`selectable_text`/`collapsible`/`scroll_ops`, offscreen screenshots, or `iced` `0.15-dev` / `egui` `0.37` widgets:** Read [`docs/UI_AND_VIEW_SPECIFICATIONS.md`](docs/UI_AND_VIEW_SPECIFICATIONS.md) (Sections 7–8 for `iced` `0.15-dev` and `egui` `0.37` widget conventions).
- **Modifying `ShellCommand`, `AppCommand`, `default_stream_keybind_specs()`, `KeybindSequence`/`PluginKeybindSpec`, `ScrollIntent` / `FocusCycleIntent`, `RouteHistory` Back/Forward (`Alt+[`/`Alt+]`), Jump List, reply nesting (`c`/`C`, `J`/`K`), `1:1` media zoom (`z`), or 4chan X filters:** Read [`docs/KEYBINDINGS_AND_FILTERS.md`](docs/KEYBINDINGS_AND_FILTERS.md).
- **Tracking or triaging local issues under `.scratch/`:** Read [`docs/agents/issue-tracker.md`](docs/agents/issue-tracker.md) and [`docs/agents/triage-labels.md`](docs/agents/triage-labels.md).

---

## 2. Build, Verification & CLI Commands

Run all commands from the repository root (the pre-commit hook runs both `clippy` and `cargo test` across the workspace):

```bash
# Mandatory verification before completing any code task (0 warnings, 100% passing tests across all features)
cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo test --workspace --all-features

# Zero-GUI runtime & plugin verification + feature-gated binary/frontend builds
cargo test -p bough-runtime
cargo test -p bough-egui
cargo test -p bough-plugin-notes --no-default-features
cargo test -p bough-plugin-chan --no-default-features
cargo check -p bough --no-default-features --features "iced,notes"
cargo check -p bough --no-default-features --features "iced,chan"
cargo check -p bough --no-default-features --features "egui,chan,notes"
cargo check -p bough-egui --no-default-features --features glow
cargo check --no-default-features --features iced
cargo check --no-default-features --features egui
cargo run -p bough
cargo run -p bough-iced --example multi_view

# Side-by-side Iced vs. egui (+ wgpu vs. glow) launch & 1,200-post auto-scroll benchmarks
cargo run --no-default-features --features egui -- https://boards.4chan.org/g/
cargo run --no-default-features --features egui-glow -- https://boards.4chan.org/g/
cargo run --features egui -- --toolkit egui https://boards.4chan.org/g/
cargo run -p bough --features egui -- --toolkit egui https://boards.4chan.org/g/ note:welcome
cargo test --test ui_thread_and_posts test_fast_auto_scroll_on_large_thread_never_exceeds_single_redraw_invalidation -- --nocapture
cargo test --no-default-features --features egui --test egui_chan_reading_views test_egui_autoscroll_1200_post_400_image_100_scroll_benchmark -- --nocapture

# Multi-plugin bough CLI (`bough <plugin_id> <subcommand>`) & GUI/IPC URL open (`--no-ipc` for side-by-side runs)
cargo run -p bough -- chan import-cookies --from-browser
cargo run -p bough -- chan download https://boards.4chan.org/g/thread/110203754
cargo run -p bough --no-default-features --features "egui,chan" -- chan screenshot /g/110203754 --posts 110203754 --width 960
cargo run -p bough -- https://boards.4chan.org/g/ note:welcome
cargo run -p bough -- --no-ipc https://boards.4chan.org/g/

# Standalone rschan CLI (`rschan <subcommand>`) & GUI/IPC URL open
cargo run -- import-cookies --from-browser
cargo run -- download https://boards.4chan.org/g/thread/110203754
cargo run -- screenshot /g/110203754 --posts 110203754 --mode all --width 960
cargo run --no-default-features --features egui -- screenshot /g/110203754 --posts 110203754 --mode all --width 960
cargo run -- rescan
cargo run -- rebuild-db
```

---

## 3. External References

- **4chan API:** https://github.com/4chan/4chan-API
- **4chan X Userscript:** https://github.com/ccd0/4chan-x
- **Kuroba-Experimental:** https://github.com/K1rakishou/Kuroba-Experimental
