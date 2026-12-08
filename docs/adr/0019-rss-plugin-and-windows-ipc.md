# Local-First `RssPlugin` (`feed-rs` + OPML) & Windows Named Pipe IPC

`RssPlugin` (`crates/scry-plugin-rss`) adds a local-first RSS 2.0, Atom, and JSON Feed 1.1 reader and offline archiver to `scry`, while `scry-runtime` gains local-only Windows Named Pipe IPC (`\\.\pipe\scry-...`) and cross-platform `arboard` CLI PNG clipboard support so Windows release binaries achieve runtime parity with Linux.

## Considered Options

- **Pure-Rust `feed-rs` + explicit `rss:`/`feed:` protocols + unclaimed feed URL auto-claim + OPML (chosen)**:
  - `feed-rs` parses RSS 2.0, Atom 1.0, and JSON Feed 1.1 in pure Rust with zero C toolchain dependencies (preserving clean cross-compilation via `cargo-xwin` and `cargo-zigbuild`).
  - Registering `RssPlugin` after `ChanPlugin`, `XPlugin`, and `RedditPlugin` guarantees zero URL-claiming collisions while still auto-claiming direct feed URLs (`.rss`, `.atom`, `.xml`, `/feed`, `/rss`) and supporting HTML `<link rel="alternate">` autodiscovery when opened via `rss:<site-url>`.
  - Local-only Windows Named Pipes (`tokio::net::windows::named_pipe::ServerOptions::reject_remote_clients(true)`) provide single-instance forwarding and `AgentBridge` RPC on Windows with zero unsafe Win32 FFI.
- **Explicit `rss:`-only routing without auto-claiming HTTP feed URLs**: Avoids any heuristic suffix matching, but forces users to manually prefix every `.xml`/`.rss`/`.atom` URL pasted into the URL bar or passed via CLI.
- **Keep Windows IPC as a compile-only no-op**: Simpler, but clicking external links or invoking CLI `scry` on Windows would always spawn duplicate windows and break live `AgentBridge` tab RPC.

## Consequences

- **Unified Multi-Source Reader**: Subscribed feeds and individual feed tabs project directly into `UnifiedFeed` (`FeedItem`), `ArchiveExplorer` (`PluginAgentOps`), `QuickSwitcher`, and `MediaLightbox` alongside 4chan, 8chan, X, and Reddit.
- **Zero-Regression Cross-Compilation**: Both `feed-rs` and Windows Named Pipe IPC compile cleanly across `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` (`cargo-zigbuild`), and `x86_64-pc-windows-msvc` (`cargo-xwin`).
- **Release Packaging**: `rss` is enabled in root `Cargo.toml` default features and included in `scripts/build.sh` / CI release builds (`<frontend>,chan,x,reddit,rss`, continuing to exclude `notes`).
