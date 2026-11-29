# bough & rschan — Agent Context (`AGENTS.md`)

9-crate Cargo workspace built around **`bough`** (`crates/bough-core` pure `serde`+`serde_json` Tree Style Tab shell domain + `WindowWorkspace<W, R>` + `PluginTabStore<S>` + `VirtualStream<SubKey>` + `StreamJumpList` + `UniversalCardSpec` / `CardMediaGrid` / `TextMeasurer` / `CardWidthMode` / `ImageScalingMode` + `AuthRecoveryState` + `CompiledSequenceMap<A>` + `DockablePanelPrefs` + `SettingsBundle`, `crates/bough-runtime` toolkit-free runtime owning `ShellCore` + `ShellProfile` + `PluginContext` + toolkit-namespaced Unix socket IPC (`<app>-<toolkit>.sock`, `--toolkit iced|egui`, & `--no-ipc`) + `ShellWorkspace` + `SettingsController` + `SharedCookieStore` + `EndpointRateLimiter` + `MediaStore` + `ScreenshotWorkerPool` + `ExternalMediaPlayer` + `PluginCore` + `RuntimeRouter` + declarative `SettingsSectionSpec<M>` + semantic `ScrollIntent` / `FocusCycleIntent` / `ClipboardPayload`, `crates/bough-iced` `iced` `0.15-dev` unified `BrowserShell` (`BrowserShell::run`) + `PluginView<C>` / `ViewPlugin<C, V>` + `ViewRouter` + `MediaCache` + `VirtualStreamController` / `KeyedVirtualColumn` / `MeasuredLayoutCache` + `UniversalCard` + `CardMediaGrid` + `AuthRecoveryBanner` + `CollapsibleContainer` + `selectable_text` + `DockablePanel` + `settings_form` + `scroll_ops` + standalone `SettingsWindow` / `bough://settings` `SettingsTab`, `crates/bough-egui` `eframe` / `egui` `0.37` + `egui_virtual_list` `0.13` immediate-mode `BrowserShell` (`BrowserShell::run`, `wgpu` default + optional `glow`) + `PluginView<C>` / `ViewRouter` + trilinear-mipmapped `CardMedia` & `PrivateMediaBytesLoader` + `EguiVirtualStreamState` / `MiddleClickAutoScroll` + `UniversalCard` + `CardMediaGrid` + `AuthRecoveryBanner` + `settings_view` + headless `egui-wgpu` offscreen `PostScreenshot`, `crates/bough-plugin-notes` feature-gated `NotesCore` + `NotesIcedView` / `NotesEguiView` starter plugin, `crates/bough-plugin-chan` multi-site (`4chan` + `8chan.moe`) offline-first imageboard & SQLite archiver feature-gated `ChanCore` + `ChanIcedView` / `ChanEguiView` plugin, `crates/bough-plugin-x` personal-session `x.com` browsing, regional trends, publishing, & two-tier SQLite archiver feature-gated `XCore` + `XIcedView` / `XEguiView` plugin, and `crates/bough` multi-plugin shell binary) plus **`rschan`** (root standalone binary & re-export crate locked to `ChanPlugin` via `ShellProfile::standalone("rschan", "rschan")`).

---

## 1. Context Pointers

Read the target document when your task matches its trigger:

- **Writing or reviewing production/test code:** Read [`CODING_STANDARDS.md`](CODING_STANDARDS.md) for zero-panic rules, `bough-core` → `bough-runtime` → `bough-{iced,egui}` & feature-gated `PluginCore` vs `PluginView` cross-toolkit zero-contamination boundaries, `ChanSite`/`ArchiveStore` & `XEndpoints`/`XStore` routing invariants, screenshot fidelity, and `ShellProfile::sandboxed`/`TestSandbox` isolation.
- **Naming domain concepts or recording architectural trade-offs:** Read [`GLOSSARY-MAP.md`](GLOSSARY-MAP.md), [`GLOSSARY.md`](GLOSSARY.md), [`crates/bough-plugin-chan/GLOSSARY.md`](crates/bough-plugin-chan/GLOSSARY.md), [`crates/bough-plugin-x/GLOSSARY.md`](crates/bough-plugin-x/GLOSSARY.md), [`docs/adr/`](docs/adr/), [`docs/research/`](docs/research/), and [`docs/agents/domain.md`](docs/agents/domain.md).
- **Modifying `crates/bough-core/`, `crates/bough-runtime/`, `crates/bough-plugin-chan/src/{model,core,cli.rs}`, `crates/bough-plugin-x/src/{model,client,core,cli.rs}`, `crates/bough/`, `src/`, `ShellCore`, `ShellProfile`, `PluginContext`, `PluginCore`, `RuntimeRouter`, `EndpointRateLimiter`, `MediaStore`, `WindowWorkspace<W, R>`, `PluginTabStore<S>`, `VirtualStream<SubKey>`, `ChanRepository`, `ArchiveStore`, `XClient`, `XStore`, `TabTree<R>`, `RouteHistory<R>`, IPC, `--toolkit`, or API endpoints:** Read [`docs/ARCHITECTURE_AND_DATA_MODELS.md`](docs/ARCHITECTURE_AND_DATA_MODELS.md).
- **Modifying `crates/bough-iced/`, `crates/bough-egui/`, `crates/bough-plugin-notes/`, `crates/bough-plugin-chan/src/{gui,egui_view}/`, `crates/bough-plugin-x/src/{iced_view,egui_view}/`, `PluginView<C>`, `SettingsSectionSpec<M>` (`KeybindCaptureRow`/`SectionHeader`), `ThemePreset`/`PluginThemeOverride`, `BrowserShell`/`ViewRouter`/`WindowWorkspace`, `Sidebar`, `bough://settings`/`settings_form`/`settings_view`, `VirtualStreamController`/`EguiVirtualStreamState`/`UniversalCard`/`UniversalCardSpec`/`CardMediaGrid`/`AuthRecoveryBanner`/`CardWidthMode`/`ImageScalingMode`, `ContainerViewMode`/`FeedItem`/`UnifiedFeed`, `DockablePanel`/`QuickReplyPanel`/`XComposer`, `media`/`selectable_text`/`collapsible`/`scroll_ops`, offscreen screenshots, or `iced` `0.15-dev` / `egui` `0.37` widgets:** Read [`docs/UI_AND_VIEW_SPECIFICATIONS.md`](docs/UI_AND_VIEW_SPECIFICATIONS.md) (Sections 7–8 for `iced` `0.15-dev` and `egui` `0.37` widget conventions).
- **Modifying `ShellCommand`, `AppCommand`, `XPlugin`/`NotesPlugin` keybinds, 36-action `SharedKeybind` (`default_stream_keybind_specs()`), `KeybindScope`/`PanelKeybind`, `KeybindSequence`/`PluginKeybindSpec`, `ScrollIntent` / `FocusCycleIntent`, `RouteHistory` Back/Forward (`Alt+[`/`Alt+]`), `StreamJumpList`, reply nesting (`c`/`C`, `J`/`K`), multi-attachment cycling (`}`/`{`, `Alt+e`, `E`), `1:1` media zoom (`z`), 4chan X filters, or `XFilterRule`s:** Read [`docs/KEYBINDINGS_AND_FILTERS.md`](docs/KEYBINDINGS_AND_FILTERS.md).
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
cargo test -p bough-plugin-x --no-default-features
cargo build --release -p bough                                                    # Iced + chan + notes + x (default)
cargo check -p bough --no-default-features --features "iced,chan,x"
cargo check -p bough --no-default-features --features "egui,chan,notes,x"
cargo check -p bough-egui --no-default-features --features glow
cargo check --no-default-features --features iced
cargo check --no-default-features --features egui
cargo run -p bough
cargo run -p bough-iced --example multi_view

# Side-by-side Iced vs. egui (+ wgpu vs. glow) launch & 1,200-post auto-scroll benchmarks
cargo run --no-default-features --features egui -- https://boards.4chan.org/g/
cargo run --no-default-features --features egui-glow -- https://boards.4chan.org/g/
cargo run --features egui -- --toolkit egui https://boards.4chan.org/g/
cargo run -p bough --features egui -- --toolkit egui https://boards.4chan.org/g/ https://8chan.moe/v/ https://x.com/explore note:welcome
cargo test --test ui_thread_and_posts test_fast_auto_scroll_on_large_thread_never_exceeds_single_redraw_invalidation -- --nocapture
cargo test --no-default-features --features egui --test egui_chan_reading_views test_egui_autoscroll_1200_post_400_image_100_scroll_benchmark -- --nocapture

# Multi-plugin bough CLI (`bough <plugin_id> <subcommand>`) & GUI/IPC URL open (`--no-ipc` for side-by-side runs)
cargo run -p bough -- chan import-cookies --from-browser
cargo run -p bough -- chan download https://boards.4chan.org/g/thread/110203754
cargo run -p bough --no-default-features --features "egui,chan" -- chan screenshot /g/110203754 --posts 110203754 --width 960
cargo run -p bough -- x import-cookies --from-browser
cargo run -p bough -- x download https://x.com/rustlang/status/1800000000000000000
cargo run -p bough -- x trends "United States"
cargo run -p bough -- x post "Hello from bough"
cargo run -p bough -- https://boards.4chan.org/g/ https://x.com/explore note:welcome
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
- **8chan.moe / LynxChan Protocol Research:** [`docs/research/8chan-moe.md`](docs/research/8chan-moe.md)
- **X Web-Session GraphQL & Trends Research:** [`docs/research/x-browsing-and-posting.md`](docs/research/x-browsing-and-posting.md)
