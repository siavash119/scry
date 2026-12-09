# scry (`scry`, `scry-chan`, & `scry-x`) — Agent Context (`AGENTS.md`)

12-crate Cargo workspace built around **`scry`** (root multi-plugin desktop browser binary in `Cargo.toml` + `src/main.rs` using `ShellProfile::multi_plugin("scry", "scry")` with default features `["iced", "chan", "notes", "x", "reddit", "rss"]`, `crates/scry-core` pure `serde`+`serde_json` Tree Style Tab shell domain + `WindowWorkspace<W, R>` + `PluginTabStore<S>` + `VirtualStream<SubKey>` + `StreamJumpList` + `InlineReplyTree` + `RichTextSpan<Link>` + `UniversalCardSpec` / `CardMediaGrid` / `TextMeasurer` / `CardWidthMode` / `ImageScalingMode` + `CookieDomainSpec` / `CookieImportSource` / `AuthRecoveryState` + `RetentionPolicy` / `ArchiveSettings` / `PluginArchiveOverride` / `ThreadArchiveState` + `Bookmark` / `VisitHistory` + `ScreenshotFilenameConfig` + `CompiledSequenceMap<A>` + `DockablePanelPrefs` + `SettingsBundle`, `crates/scry-runtime` toolkit-free runtime owning `ShellCore` + `ShellProfile` + `PluginContext` + `scry://settings`, `scry://archive` (`ArchiveExplorer`), & `scry://unclaimed` system routes + `QuickSwitcher` + `MediaLightbox` + `AgentBridge` (`--json` CLI `fetch`/`search`/`archive`/`export`/`save-media`/`tabs`/`open`, stdio `scry mcp`, & local IPC RPC) + desktop notifications + toolkit-namespaced Unix socket (`<app>-<toolkit>.sock`) & Windows Named Pipe (`\\.\pipe\scry-...`) IPC (`--toolkit iced|egui`, `--no-ipc`) + cross-platform `arboard` CLI PNG clipboard + `ShellWorkspace` + `SettingsController` + `SharedCookieStore` + `EndpointRateLimiter` + `MediaStore` + plugin-agnostic `rolling_cache` (`AppRollingCacheStats { by_plugin, other_bytes }`, `plan_rolling_evictions`, `RollingPruneThrottle`, `inspect_app_rolling_cache`, `clear_app_rolling_cache`, `SavedMedia` helpers) + `archive_settings_ui` (`build_archive_settings_card`) + `ScreenshotWorkerPool` + `ExternalMediaPlayer` / `download_with_yt_dlp_blocking` + `CompiledTextMatcher` + `verified_io` (`write_atomic_0600` & magic-byte/digest verifiers) + `PluginCore` + `RuntimeRouter` + declarative `SettingsSectionSpec<M>` + semantic `ScrollIntent` / `FocusCycleIntent` / `ClipboardPayload`, `crates/scry-iced` `iced` `0.15-dev` unified `BrowserShell` (`BrowserShell::run` & `BrowserShell::run_standalone`) + `PluginView<C>` / `ViewPlugin<C, V>` + `ViewRouter` + `MediaCache` + `VirtualStreamController` / `KeyedVirtualColumn` / `MeasuredLayoutCache` + `UniversalCard` + `CardMediaGrid` + `AuthRecoveryBanner` + `archive_toolbar` + `ArchiveExplorer` + `QuickSwitcher` + `MediaLightbox` + `rich_text` + `CollapsibleContainer` + `selectable_text` + `DockablePanel` + `settings_form` + `scroll_ops` + standalone `SettingsWindow` / `scry://settings` `SettingsTab`, `crates/scry-egui` `eframe` / `egui` `0.38` + `egui_virtual_list` `0.13` immediate-mode `BrowserShell` (`BrowserShell::run` & `BrowserShell::run_standalone`, `wgpu` default + optional `glow`) + `PluginView<C>` / `ViewRouter` + trilinear-mipmapped `CardMedia` & `PrivateMediaBytesLoader` + `EguiVirtualStreamState` / `MiddleClickAutoScroll` + `UniversalCard` + `CardMediaGrid` + `AuthRecoveryBanner` + `archive_toolbar` + `ArchiveExplorer` + `QuickSwitcher` + `MediaLightbox` + `rich_text` (`RichTextCache` + `Galley` hit-testing) + `settings_view` + headless `egui-wgpu` offscreen `StreamScreenshot`, `crates/scry-plugin-notes` feature-gated `NotesCore` + `NotesIcedView` / `NotesEguiView` starter plugin, `crates/scry-plugin-chan` multi-site (`4chan` + `8chan.moe`) offline-first imageboard & two-tier `RollingCache` / `ThreadArchive` SQLite archiver feature-gated `ChanCore` + `ChanIcedView` / `ChanEguiView` plugin, `crates/scry-plugin-x` personal-session `x.com` browsing, regional trends, publishing, & two-tier SQLite archiver feature-gated `XCore` + `XIcedView` / `XEguiView` plugin, `crates/scry-plugin-reddit` read-only `reddit.com` / `redd.it` browsing, comment-tree reader, & two-tier SQLite archiver feature-gated `RedditCore` + `RedditIcedView` / `RedditEguiView` plugin, and `crates/scry-plugin-rss` local-first RSS 2.0 / Atom / JSON Feed 1.1 reader, OPML manager, & two-tier SQLite archiver feature-gated `RssCore` + `RssIcedView` / `RssEguiView` plugin) plus thin standalone single-plugin binaries **`crates/scry-chan`** (`ShellProfile::standalone("scry-chan", "scry-chan")`) and **`crates/scry-x`** (`ShellProfile::standalone("scry-x", "scry-x")`).

---

## 1. Context Pointers

Read the target document when your task matches its trigger:

- **Writing or reviewing production/test code:** Read [`CODING_STANDARDS.md`](CODING_STANDARDS.md) for zero-panic rules, `scry-core` → `scry-runtime` → `scry-{iced,egui}` & feature-gated `PluginCore` vs `PluginView` cross-toolkit zero-contamination boundaries, `ChanSite`/`ArchiveStore` & `XEndpoints`/`XStore` routing invariants, screenshot fidelity, `ShellProfile::sandboxed`/`TestSandbox` isolation, and the mandatory `docs/spec/` anti-drift rule.
- **Language- & framework-agnostic clean-room specification (`docs/spec/`):** Read [`docs/spec/README.md`](docs/spec/README.md) for the complete 14-document portable specification suite (`01`–`13`). **Mandatory Anti-Drift Rule:** Any change to observable behavior, SQLite DDL, JSON config/session/cookie schemas, HTTP/GraphQL/RSS/MCP/IPC wire protocols, `ShellCommand` / `SharedKeybind` / plugin keybinds, or UI layout invariants **MUST** update the corresponding `docs/spec/*.md` file(s) in the same commit (enforced by `docs_spec_suite_completeness_and_anti_drift_guard` in `tests/workspace_hygiene_and_arch_guards.rs`). Keep `docs/spec/*.md` strictly language- and framework-agnostic (zero Rust/Cargo/Iced/egui idioms).
- **Naming domain concepts or recording architectural trade-offs:** Read [`GLOSSARY-MAP.md`](GLOSSARY-MAP.md), [`GLOSSARY.md`](GLOSSARY.md), [`crates/scry-plugin-chan/GLOSSARY.md`](crates/scry-plugin-chan/GLOSSARY.md), [`crates/scry-plugin-x/GLOSSARY.md`](crates/scry-plugin-x/GLOSSARY.md), [`crates/scry-plugin-reddit/GLOSSARY.md`](crates/scry-plugin-reddit/GLOSSARY.md), [`crates/scry-plugin-rss/GLOSSARY.md`](crates/scry-plugin-rss/GLOSSARY.md), [`docs/adr/`](docs/adr/), [`docs/research/`](docs/research/), and [`docs/agents/domain.md`](docs/agents/domain.md).
- **Modifying `crates/scry-core/`, `crates/scry-runtime/`, `crates/scry-plugin-chan/src/{model,core,cli.rs}`, `crates/scry-plugin-x/src/{model,client,core,cli.rs}`, `crates/scry-plugin-reddit/src/{model,core,store.rs,cli.rs}`, `crates/scry-plugin-rss/src/{model,core,store.rs,cli.rs}`, `crates/scry-chan/`, `crates/scry-x/`, `src/`, `ShellCore`, `ShellProfile`, `PluginContext`, `PluginCore`, `RuntimeRouter`, `AgentBridge` (`scry mcp`, `--json` CLI, IPC RPC), `EndpointRateLimiter`, `MediaStore`, `RetentionPolicy`, `ThreadArchiveState`, `rolling_cache` (`AppRollingCacheStats`, `SavedMedia`), `verified_io`, `CompiledTextMatcher`, `WindowWorkspace<W, R>`, `PluginTabStore<S>`, `VirtualStream<SubKey>`, `InlineReplyTree`, `ChanRepository`, `ArchiveStore`, `XClient`, `XStore`, `RedditStore`, `RssStore`, `TabTree<R>`, `RouteHistory<R>`, Unix/Windows Named Pipe IPC, `--toolkit`, or API endpoints:** Read [`docs/ARCHITECTURE_AND_DATA_MODELS.md`](docs/ARCHITECTURE_AND_DATA_MODELS.md).
- **Modifying `crates/scry-iced/`, `crates/scry-egui/`, `crates/scry-plugin-notes/`, `crates/scry-plugin-chan/src/{gui,egui_view}/`, `crates/scry-plugin-x/src/{iced_view,egui_view}/`, `crates/scry-plugin-reddit/src/{iced_view,egui_view}/`, `crates/scry-plugin-rss/src/{iced_view,egui_view}/`, `PluginView<C>`, `SettingsSectionSpec<M>` (`KeybindCaptureRow`/`SectionHeader`), `ThemePreset`/`PluginThemeOverride`, `BrowserShell`/`ViewRouter`/`WindowWorkspace`, `Sidebar`, `scry://settings`/`settings_form`/`settings_view`, `ArchiveExplorer` (`scry://archive`), `QuickSwitcher`, `MediaLightbox`, `VirtualStreamController`/`EguiVirtualStreamState`/`UniversalCard`/`UniversalCardSpec`/`CardMediaGrid`/`AuthRecoveryBanner`/`archive_toolbar`/`RichTextSpan`/`RichTextCache`/`CardWidthMode`/`ImageScalingMode`, `ContainerViewMode`/`FeedItem`/`UnifiedFeed`, `DockablePanel`/`QuickReplyPanel`/`XComposer`, `media`/`selectable_text`/`collapsible`/`scroll_ops`, offscreen `StreamScreenshot`s, or `iced` `0.15-dev` / `egui` `0.38` widgets:** Read [`docs/UI_AND_VIEW_SPECIFICATIONS.md`](docs/UI_AND_VIEW_SPECIFICATIONS.md) (Sections 7–8 for `iced` `0.15-dev` and `egui` `0.38` widget conventions).
- **Modifying `ShellCommand` (42 actions including `QuickSwitcher`, `ArchiveExplorer`, `Bookmark`, `NextUnreadTab` `Ctrl+Alt+u`), `AppCommand`, `XPlugin`/`RedditPlugin`/`RssPlugin`/`NotesPlugin` keybinds, 57-action `SharedKeybind` (`default_stream_keybind_specs()`), `CountPrefix` (`[count]g`/`G`/`j`/`k`/`e`/`z`/`Z`), `KeybindScope`/`PanelKeybind`, `KeybindSequence`/`PluginKeybindSpec`, `ScrollIntent` / `FocusCycleIntent`, `RouteHistory` Back/Forward (`Alt+[`/`Alt+]`), `StreamJumpList`, reply nesting (`c`/`C`, `J`/`K`, `h`/`l`, `T`), multi-attachment cycling (`}`/`{`, `Alt+e`, `E`), `1:1` media zoom (`z`), `MediaLightbox` (`Z`), copy (`y`/`Y`/`Alt+y`), archiving & `SavedMedia` (`A`, `Alt+Shift+a`, `S`, `Alt+Shift+s`, `Ctrl+e`), 4-plugin `StreamSelection` & `StreamScreenshot` (`Alt+s`, `Ctrl+Alt+s`, `Alt+Shift+v`, `P`, `Ctrl+Shift+p`, `Alt+Shift+p`), 4chan X filters (`stub;`), or `XFilterRule`s / `FeedFilterRule`s:** Read [`docs/KEYBINDINGS_AND_FILTERS.md`](docs/KEYBINDINGS_AND_FILTERS.md).
- **Tracking or triaging local issues under `.scratch/`:** Read [`docs/agents/issue-tracker.md`](docs/agents/issue-tracker.md) and [`docs/agents/triage-labels.md`](docs/agents/triage-labels.md).

---

## 2. Build, Verification & CLI Commands

Run all commands from the repository root (the pre-commit hook runs both `clippy` and `cargo test` across the workspace):

```bash
# Mandatory verification before completing any code task (0 warnings, 100% passing tests across all features)
cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo test --workspace --all-features

# Zero-GUI runtime & plugin verification + feature-gated binary/frontend builds
cargo test --no-default-features
cargo test -p scry-runtime
cargo test -p scry-egui
cargo test -p scry-plugin-notes --no-default-features
cargo test -p scry-plugin-chan --no-default-features
cargo test -p scry-plugin-x --no-default-features
cargo test -p scry-plugin-reddit --no-default-features
cargo test -p scry-plugin-rss --no-default-features
cargo build --release                                                             # Multi-plugin scry (iced + chan + notes + x + reddit + rss)
cargo check --no-default-features --features "iced,chan,x,reddit,rss"
cargo check --no-default-features --features "egui,chan,notes,x,reddit,rss"
cargo check --no-default-features --features "egui-glow,chan,notes,x,reddit,rss"
cargo check -p scry-egui --no-default-features --features glow
cargo check -p scry-chan --no-default-features --features iced
cargo check -p scry-chan --no-default-features --features egui
cargo check -p scry-chan --no-default-features --features egui-glow
cargo check -p scry-x --no-default-features --features iced
cargo check -p scry-x --no-default-features --features egui
cargo check -p scry-x --no-default-features --features egui-glow
cargo run
cargo run -p scry-iced --example multi_view

# Side-by-side Iced vs. egui (+ wgpu vs. glow) launch & 1,200-post auto-scroll benchmarks
cargo run --no-default-features --features "egui,chan,notes,x" -- https://boards.4chan.org/g/ https://8chan.moe/v/ https://x.com/explore note:welcome
cargo run --no-default-features --features "egui-glow,chan,notes,x" -- https://boards.4chan.org/g/
cargo run --features egui -- --toolkit egui https://boards.4chan.org/g/
cargo test -p scry-plugin-chan --test ui_thread_and_posts test_fast_auto_scroll_on_large_thread_never_exceeds_single_redraw_invalidation -- --nocapture
cargo test -p scry-plugin-chan --no-default-features --features egui --test egui_chan_reading_views test_egui_autoscroll_1200_post_400_image_100_scroll_benchmark -- --nocapture

# Top-level & multi-plugin scry CLI (`scry <subcommand>` / `scry <plugin_id> <subcommand>`) & GUI/IPC URL open (`--no-ipc` for side-by-side runs)
cargo run -- import-cookies --from-browser
cargo run -- download https://boards.4chan.org/g/thread/110203754
cargo run -- screenshot https://x.com/rustlang/status/1800000000000000000 --width 960
cargo run -- chan import-cookies --from-browser
cargo run -- chan download https://boards.4chan.org/g/thread/110203754
cargo run --no-default-features --features "egui,chan" -- chan screenshot /g/110203754 --posts 110203754 --width 960
cargo run -- x import-cookies --from-browser
cargo run -- x download https://x.com/rustlang/status/1800000000000000000
cargo run -- x screenshot https://x.com/rustlang/status/1800000000000000000 --width 960
cargo run -- x trends "United States"
cargo run -- x post "Hello from scry"
cargo run -- reddit download https://www.reddit.com/r/rust/comments/1abcdef/example/
cargo run -- reddit screenshot https://www.reddit.com/r/rust/comments/1abcdef/example/ --width 960
cargo run -- rss screenshot https://blog.rust-lang.org/feed.xml --width 960
cargo run -- fetch https://boards.4chan.org/g/catalog --json
cargo run -- mcp
cargo run -- https://boards.4chan.org/g/ https://x.com/explore note:welcome
cargo run -- --no-ipc https://boards.4chan.org/g/

# Standalone scry-chan & scry-x CLI (`<bin> <subcommand>`) & GUI/IPC URL open
cargo run -p scry-chan -- import-cookies --from-browser
cargo run -p scry-chan -- download https://boards.4chan.org/g/thread/110203754
cargo run -p scry-chan -- screenshot /g/110203754 --posts 110203754 --mode all --width 960
cargo run -p scry-chan --no-default-features --features egui -- screenshot /g/110203754 --posts 110203754 --mode all --width 960
cargo run -p scry-chan -- rescan
cargo run -p scry-chan -- rebuild-db
cargo run -p scry-x -- import-cookies --from-browser
cargo run -p scry-x -- download https://x.com/rustlang/status/1800000000000000000
cargo run -p scry-x -- screenshot https://x.com/rustlang/status/1800000000000000000 --width 960
cargo run -p scry-x -- trends "United States"
cargo run -p scry-x -- post "Hello from scry-x"
```

---

## 3. External References

- **4chan API:** https://github.com/4chan/4chan-API
- **4chan X Userscript:** https://github.com/ccd0/4chan-x
- **Kuroba-Experimental:** https://github.com/K1rakishou/Kuroba-Experimental
- **8chan.moe / LynxChan Protocol Research:** [`docs/research/8chan-moe.md`](docs/research/8chan-moe.md)
- **X Web-Session GraphQL & Trends Research:** [`docs/research/x-browsing-and-posting.md`](docs/research/x-browsing-and-posting.md)
