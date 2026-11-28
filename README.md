# bough & rschan

A fast, offline-first, mouseless Tree Style Tab desktop browser shell (**`bough`**) and standalone imageboard client (**`rschan`**) written in Rust, supporting both **`iced`** and **`egui`** UI frontends:

- **`bough` (`crates/bough`)**: Multi-plugin browser shell bundling **`ChanPlugin`** (`4chan` + `8chan.moe` + FoolFuuka external archives), **`XPlugin`** (`x.com` / `twitter.com` personal-session browsing, regional trends, publishing, and local archiving), and **`NotesPlugin`** (`note:` workspace notes & scratchpad).
- **`rschan` (root package)**: Standalone single-plugin distribution locked to **`ChanPlugin`**.

## Features

- **Tree Style Tab Multi-Window Shell**: Hierarchical collapsible tabs, cross-window drag-and-drop & tear-off, Private Tabs & Private Windows (`🕶️`), per-tab `RouteHistory` (`Alt+[` / `Alt+]`), and cross-plugin `Container` folders (`PluginMerged`, `UnifiedFeed`, `FolderOverview`).
- **Multi-Site Imageboards (`ChanPlugin`)**: `4chan` and `8chan.moe` (LynxChan) browsing, `MultiBoard` (`/{b1}+{b2}/`, `/overboard/`, `/sfw/`) aggregation, Quick Reply / New Thread posting, multi-attachment `PostCard`s (`0..N` files per post), FoolFuuka `404` recovery & cross-thread `>>>/board/post` quote resolution, offscreen PNG post/thread screenshots, local SQLite + media archiver, and 4chan X post filters.
- **Personal-Session X (`XPlugin`)**: `x.com` / `twitter.com` `ConversationThread`s (Threaded & Flat chronological modes), `Home` (`For You` / `Following`), `UserProfile`s, `Search`, `Bookmarks`, `Lists`, 467-WOEID regional `Trends` & `Explore`, workspace-scoped post/reply/quote composer with chunked image/GIF/video uploads, local `XFilterRule`s (`Hide` or `CollapseStub`), and two-tier SQLite WAL storage (`RollingCache` + `PinnedArchive`).
- **Mouseless Vim-Style Navigation**: Customizable multi-key chord sequences (`KeybindSequence`), per-tab `StreamJumpList` (`Ctrl+o` / `Ctrl+i`), inline recursive reply nesting (`c` / `C`, `J` / `K`), `Fit ↔ 1:1` media zoom (`z`), and regex in-page search (`/`).
- **19-Token Theming & Dual Toolkits**: 8 built-in `ThemePreset`s (`Dark`, `Light`, `CatppuccinMocha`, `LightsOut`, `YotsubaB`, `Yotsuba`, `Tomorrow`, `Photon`) plus per-plugin `Custom` overrides, running natively on `iced` (default) or `egui` (`wgpu` / `glow`).

## Building

```bash
# Build multi-plugin `bough` (default features: iced + chan + notes + x) -> ./target/release/bough
cargo build --release -p bough

# Build `bough` with only chan + x on Iced (excluding notes)
cargo build --release -p bough --no-default-features --features "iced,chan,x"

# Build `bough` on egui (wgpu) with chan + notes + x
cargo build --release -p bough --no-default-features --features "egui,chan,notes,x"

# Build `bough` with both Iced and egui compiled in (select at launch via `--toolkit iced|egui`)
cargo build --release -p bough --features egui

# Build standalone `rschan` (ChanPlugin only) -> ./target/release/rschan
cargo build --release
```

## Running & CLI Usage

```bash
# Launch multi-plugin `bough` GUI (or forward URLs to running instance over IPC)
./target/release/bough
./target/release/bough https://boards.4chan.org/g/ https://8chan.moe/v/ https://x.com/explore note:welcome

# Headless `bough` CLI subcommands (`bough <plugin_id> <subcommand>`)
./target/release/bough chan import-cookies --from-browser
./target/release/bough chan download https://boards.4chan.org/g/thread/110203754
./target/release/bough chan screenshot /g/110203754 --posts 110203754 --width 960
./target/release/bough x import-cookies --from-browser
./target/release/bough x download https://x.com/rustlang/status/1800000000000000000
./target/release/bough x trends "United States"
./target/release/bough x post "Hello from bough"

# Standalone `rschan` GUI & CLI
./target/release/rschan
./target/release/rschan download https://boards.4chan.org/g/thread/110203754
```

## Tips

- `g/catalog` or `8chan.moe/v/catalog` in the URL bar goes directly to a board catalog; `g+sci` opens a merged `MultiBoard`; `https://x.com/explore` opens regional X trends.
- `Alt+o`, middle-click, or Ctrl-click opens a thread/post in a background child tab (blinks in the tab tree if already open).
- `Alt+t` (or `Ctrl+Shift+g`) opens a `Container` folder tab (`PluginMerged`, cross-plugin `UnifiedFeed`, or `FolderOverview`).
- `j` / `k` selects next/prev post; `g` / `G` (or `g g` / `G` in X & Unified Feed) jumps to top/bottom; `Ctrl+o` / `Ctrl+i` steps back/forward in the stream jump list.
- In `ChanPlugin`: `c` / `C` expands/collapses nested replies, `J` / `K` steps through nested reply trees, `}` / `{` cycles multi-file post attachments (`Alt+e` expands all attachments on a post), `i` toggles images-only mode, `v` toggles gallery grid, and `q` / `a` opens Quick Reply.
- In `XPlugin`: `1`–`4` or `{` / `}` selects/expands media grid tiles, `t` toggles `Threaded` vs `Flat` chronological conversation view, `f` likes, `b` bookmarks, `R` reposts/quotes, `p` pins/archives the thread locally, `L` opens the 467-WOEID trend location picker, and `a` / `q` / `Q` opens the X post composer (`Ctrl+Enter` submits).
- `/` opens the in-page regex search bar (`n` next match, `N` previous match); `Ctrl+l` focuses the URL bar; `Ctrl+,` opens Settings.

## License

This project is licensed under the [GNU General Public License v3.0 or later](LICENSE) (`GPL-3.0-or-later`).
